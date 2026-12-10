// SPDX-License-Identifier: GPL-3.0-only
//! A short description of a computer: system, processor, memory.

use super::{CommandRunner, Platform, csv_fields};
use crate::{Error, Result};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub host: String,
    /// `Ubuntu 24.04.1 LTS`, `Microsoft Windows 11 Pro`...
    pub os: String,
    /// A short id for icons: `ubuntu`, `arch`, `windows`...
    pub os_id: String,
    pub kernel: String,
    pub arch: String,
    /// Maker and model of the machine, when known.
    pub machine: String,
    pub cpu: String,
    /// Logical processors, when known.
    pub cores: Option<usize>,
    /// Bytes.
    pub memory_total: Option<u64>,
    pub memory_free: Option<u64>,
    pub uptime_secs: Option<u64>,
}

/// Name and id from `os-release`.
pub fn parse_os_release(text: &str) -> (String, String) {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches(['"', '\'']).to_string())
        })
    };
    (value("PRETTY_NAME").or_else(|| value("NAME")).unwrap_or_default(), value("ID").unwrap_or_default())
}

/// Processor name and number of logical processors from `/proc/cpuinfo`.
pub fn parse_cpuinfo(text: &str) -> (String, Option<usize>) {
    let fields = || text.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim(), v.trim()));
    let cores = fields().filter(|(k, _)| *k == "processor").count();
    let name = ["model name", "Model", "Hardware", "cpu model"]
        .iter()
        .find_map(|want| fields().find(|(k, v)| k == want && !v.is_empty()))
        .map(|(_, v)| v.split_whitespace().collect::<Vec<_>>().join(" "));
    (name.unwrap_or_default(), Some(cores).filter(|c| *c > 0))
}

/// Total and available memory in bytes from `/proc/meminfo`.
pub fn parse_meminfo(text: &str) -> (Option<u64>, Option<u64>) {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            (k == key).then(|| {
                v.split_whitespace().next()?.parse::<u64>().ok().and_then(|kb| kb.checked_mul(1024))
            })?
        })
    };
    (value("MemTotal"), value("MemAvailable").or_else(|| value("MemFree")))
}

/// Read what `systeminfo /fo csv` prints. Columns go by position, because their names are translated.
pub fn parse_systeminfo(text: &str) -> Result<Summary> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let row = lines.nth(1).ok_or_else(|| Error::Invalid("systeminfo printed nothing".into()))?;
    let fields = csv_fields(row);
    let field = |at: usize| fields.get(at).map(|f| f.trim().to_string()).unwrap_or_default();
    let memory = |at: usize| {
        let digits: String = field(at).chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u64>().ok().and_then(|mb| mb.checked_mul(1024 * 1024))
    };
    // "1 Processor(s) Installed.,[01]: Intel64 Family 6 Model 183 ~2400 Mhz"
    let processors = field(14);
    let cpu = processors.split_once("]: ").map_or(processors.as_str(), |(_, name)| name);
    let cpu = cpu.split(",[").next().unwrap_or_default().trim().to_string();
    let machine = format!("{} {}", field(11), field(12)).trim().to_string();
    Ok(Summary {
        host: field(0),
        os: field(1),
        os_id: "windows".into(),
        kernel: field(2),
        arch: field(13),
        machine,
        cpu,
        cores: None,
        memory_total: memory(22),
        memory_free: memory(23),
        uptime_secs: None,
    })
}

/// Describe the computer `runner` reaches. On Linux, anything unreadable is left empty.
pub async fn summary(runner: &dyn CommandRunner, platform: Platform) -> Result<Summary> {
    if platform == Platform::Windows {
        return parse_systeminfo(&runner.run("systeminfo", &["/fo", "csv"]).await?);
    }
    let read = async |path: &str| runner.run("cat", &[path]).await.map(|t| t.trim().to_string());
    let (os, os_id) = parse_os_release(&read("/etc/os-release").await.unwrap_or_default());
    let (cpu, cores) = parse_cpuinfo(&read("/proc/cpuinfo").await?);
    let (memory_total, memory_free) = parse_meminfo(&read("/proc/meminfo").await?);
    let uptime = read("/proc/uptime").await.unwrap_or_default();
    let whole = uptime.split(['.', ' ']).next().unwrap_or_default();
    Ok(Summary {
        host: read("/proc/sys/kernel/hostname").await.unwrap_or_default(),
        os,
        os_id,
        kernel: read("/proc/sys/kernel/osrelease").await.unwrap_or_default(),
        arch: runner.run("uname", &["-m"]).await.unwrap_or_default().trim().to_string(),
        machine: read("/sys/class/dmi/id/product_name").await.unwrap_or_default(),
        cpu,
        cores,
        memory_total,
        memory_free,
        uptime_secs: whole.parse().ok(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::Recorded;
    use super::*;

    #[tokio::test]
    async fn linux_summary_comes_from_proc() {
        let runner = Recorded::new(&[
            ("cat /etc/os-release", "NAME=\"Ubuntu\"\nID=ubuntu\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n"),
            (
                "cat /proc/cpuinfo",
                "processor\t: 0\nmodel name\t: AMD  EPYC 7B13\n\nprocessor\t: 1\nmodel name\t: AMD  EPYC 7B13\n",
            ),
            (
                "cat /proc/meminfo",
                "MemTotal:       2048 kB\nMemFree:         100 kB\nMemAvailable:    1024 kB\n",
            ),
            ("cat /proc/uptime", "3661.52 100.00\n"),
            ("cat /proc/sys/kernel/hostname", "web1\n"),
            ("cat /proc/sys/kernel/osrelease", "6.8.0-31-generic\n"),
            ("uname -m", "x86_64\n"),
        ]);
        let s = summary(&runner, Platform::Linux).await.unwrap();
        assert_eq!((s.os.as_str(), s.os_id.as_str()), ("Ubuntu 24.04.1 LTS", "ubuntu"));
        assert_eq!((s.cpu.as_str(), s.cores), ("AMD EPYC 7B13", Some(2)));
        assert_eq!((s.memory_total, s.memory_free), (Some(2048 * 1024), Some(1024 * 1024)));
        assert_eq!((s.host.as_str(), s.kernel.as_str()), ("web1", "6.8.0-31-generic"));
        assert_eq!((s.arch.as_str(), s.uptime_secs, s.machine.as_str()), ("x86_64", Some(3661), ""));
    }

    #[test]
    fn arm_boards_have_a_processor_name_too() {
        let (cpu, cores) = parse_cpuinfo("processor\t: 0\nBogoMIPS\t: 108.00\n\nModel\t\t: Raspberry Pi 5\n");
        assert_eq!((cpu.as_str(), cores), ("Raspberry Pi 5", Some(1)));
        assert_eq!(parse_cpuinfo(""), (String::new(), None));
    }

    #[test]
    fn memory_too_big_to_count_is_left_out() {
        assert_eq!(parse_meminfo("MemTotal: 18014398509481984 kB\nMemFree: 4 kB\n"), (None, Some(4096)));
    }

    #[tokio::test]
    async fn windows_summary_goes_by_position() {
        let text = "\"Hostname\",\"Betriebssystemname\"\r\n\"PC7\",\"Microsoft Windows 11 Pro\",\"10.0.26200 N/A Build 26200\",\"Microsoft\",\"Standalone\",\"Multi\",\"me\",\"\",\"id\",\"date\",\"boot\",\"Dell Inc.\",\"XPS 15\",\"x64-based PC\",\"1 Processor(s) Installed.,[01]: Intel64 Family 6 Model 183 ~2400 Mhz\",\"BIOS\",\"C:\\Windows\",\"C:\\Windows\\system32\",\"dev\",\"en\",\"en\",\"UTC\",\"32,526 MB\",\"20.011 MB\"\r\n";
        let runner = Recorded::new(&[("systeminfo /fo csv", text)]);
        let s = summary(&runner, Platform::Windows).await.unwrap();
        assert_eq!((s.host.as_str(), s.os.as_str()), ("PC7", "Microsoft Windows 11 Pro"));
        assert_eq!((s.machine.as_str(), s.arch.as_str()), ("Dell Inc. XPS 15", "x64-based PC"));
        assert_eq!(s.cpu, "Intel64 Family 6 Model 183 ~2400 Mhz");
        assert_eq!((s.memory_total, s.memory_free), (Some(32526 << 20), Some(20011 << 20)));
        assert!(parse_systeminfo("only a header").is_err());
    }
}
