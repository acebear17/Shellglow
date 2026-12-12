// SPDX-License-Identifier: GPL-3.0-only
//! Every built-in script, run as shipped against recorded output of real commands.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::*;
use serde_json::{Value, json};
use shellglow_script::execution::*;
use shellglow_script::metadata;
use shellglow_script::permissions::Capability;
use shellglow_script::providers::mock::{MockWorld, Reply};
use shellglow_script::registry::EXAMPLES;

const HOSTS: &[&str] = &["web01", "web02", "db01"];

const CERTIFICATES: &str = r#"command -v openssl >/dev/null 2>&1 || { echo "openssl isn't installed" >&2; exit 1; }; l=$(find -L '/etc/letsencrypt/live' -maxdepth 3 -type f \( -name '*.pem' -o -name '*.crt' -o -name '*.cer' \)) || exit 1; n=0; printf '%s\n' "$l" | while IFS= read -r f; do [ -n "$f" ] || continue; n=$((n+1)); if [ $n -gt 200 ]; then echo more; break; fi; e=$(openssl x509 -noout -enddate -in "$f" 2>/dev/null) && printf '%s\t%s\n' "$e" "$f"; done; true"#;

const PACKAGES: &str = "if command -v dpkg-query >/dev/null 2>&1; then echo dpkg; dpkg-query -W -f='${Package} ${Version} ${db:Status-Abbrev}\\n' openssl openssh-server curl; elif command -v rpm >/dev/null 2>&1; then echo rpm; rpm -q --qf '%{NAME} %{VERSION}-%{RELEASE}\\n' openssl openssh-server curl; elif command -v pacman >/dev/null 2>&1; then echo pacman; pacman -Q openssl openssh-server curl; elif command -v apk >/dev/null 2>&1; then echo apk; apk info -v -e openssl openssh-server curl; else echo none; fi 2>/dev/null; true";

const MEMINFO: &str = "MemTotal:       16384000 kB\nMemFree:         1024000 kB\nMemAvailable:    4096000 kB\nBuffers:          200000 kB\nCached:          2800000 kB\nSwapTotal:       2048000 kB\nSwapFree:        1024000 kB\n";

fn examples() -> impl Iterator<Item = (&'static str, &'static str)> {
    EXAMPLES.iter().map(|b| (b.file_name.trim_end_matches(".lua"), b.source))
}

fn request(name: &str, hosts: &[&str], params: Value) -> ExecutionRequest {
    let mut r = ExecutionRequest::new(ScriptSource::Library(format!("builtin:{name}")));
    r.params = params.as_object().unwrap().clone().into_iter().collect();
    on(r, hosts)
}

/// Runs a script on three hosts, the last of which doesn't answer, and returns its rows.
async fn rows_with(world: MockWorld, name: &str, params: Value) -> Vec<Value> {
    world.unreachable("db01");
    let bed = with(Options { world, ..Options::default() });
    let result = bed.ok(request(name, HOSTS, params)).await;
    assert_eq!(result["failed"], 1, "{name}: {result} {:?}", bed.world.log());
    assert_eq!(bed.world.open_channels(), 0, "{name} left a connection open");
    assert!(
        bed.world.log().iter().all(|l| ["connect ", "exec ", "close "].iter().any(|p| l.starts_with(p))),
        "{name}"
    );
    let rows = result["rows"].as_array().unwrap().clone();
    assert_eq!(bed.world.reports().len(), 1, "{name} shows one report");
    assert!(
        rows.iter().any(|r| r["host"] == "db01" && r["status"] == "failed: connection.failed"),
        "{name}: {rows:?}"
    );
    rows.into_iter().filter(|r| r["host"] != "db01").collect()
}

async fn rows(replies: &[(&str, &str)], name: &str) -> Vec<Value> {
    let world = MockWorld::fleet();
    for (command, out) in replies {
        world.reply("*", command, Reply::ok(out));
    }
    rows_with(world, name, json!({})).await
}

#[test]
fn every_example_is_clean_described_and_asks_for_nothing_that_changes_a_server() {
    assert_eq!(EXAMPLES.len(), 20);
    let mut ids = std::collections::BTreeSet::new();
    for (name, source) in examples() {
        let (meta, diagnostics) = metadata::parse(source);
        assert!(diagnostics.is_empty(), "{name}: {diagnostics:?}");
        assert!(ids.insert(meta.id.clone().unwrap()), "{name}: id used twice");
        assert_eq!(meta.id.as_deref(), Some(format!("shellglow.{name}").as_str()));
        assert!(!meta.description.is_empty() && !meta.tags.is_empty(), "{name}");
        assert!(meta.read_only, "{name}");
        assert!(meta.examples.is_empty() || meta.examples.iter().all(|e| !e.is_empty()));
        for c in meta.requested() {
            use Capability::*;
            assert!(
                matches!(c, SessionsConnect | SessionsExecute | FilesRemoteRead | HostsRead | ReportsExport),
                "{name} asks for {c:?}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_example_needs_a_host() {
    let bed = bed();
    for (name, _) in examples().filter(|(n, _)| *n != "host-inventory-export") {
        let r = bed.run(request(name, &[], json!({}))).await;
        assert_eq!(r.status, Status::Failed, "{name}");
        assert!(["no_hosts", "invalid_argument"].contains(&code(&r)), "{name}: {:?}", r.error);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_fails_is_reported_for_its_host_and_the_others_go_on() {
    let world = MockWorld::fleet();
    world.reply("web01", "cat /proc/uptime", Reply::ok("93784.11 180000.00\n"));
    world.reply(
        "web02",
        "cat /proc/uptime",
        Reply { stderr: "cat: permission denied\n".into(), exit_code: 1, ..Reply::default() },
    );
    let bed = with(Options { world, ..Options::default() });
    let result = bed.ok(request("uptime", &["web01", "web02"], json!({}))).await;
    assert_eq!(result["failed"], 1);
    assert_eq!(result["rows"][0]["uptime"], "1 days 02:03");
    assert_eq!(result["rows"][1]["status"], "failed: command.failed");
    assert_eq!(bed.world.open_channels(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn linux_health() {
    let fixture = [
        ("cat /proc/loadavg", "3.60 1.20 0.90 2/345 12345\n"),
        ("nproc", "4\n"),
        ("cat /proc/meminfo", MEMINFO),
        (
            "df -P /",
            "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 41152736 20000000 19000000 52% /\n",
        ),
        ("cat /proc/uptime", "864000.50 100.00\n"),
    ];
    let r = rows(&fixture, "linux-health").await;
    assert_eq!(r.len(), 2);
    assert_eq!(
        r[0],
        json!({"host": "web01", "status": "high load", "load": 3.6, "cpus": 4, "memory_percent": 75, "disk_percent": 52, "uptime_days": 10})
    );
    let mut old = fixture;
    old[2].1 = "MemTotal: 1000 kB\nMemFree: 20 kB\nBuffers: 5 kB\nCached: 5 kB\nSwapCached: 900 kB\n";
    let r = rows(&old, "linux-health").await;
    assert_eq!((&r[0]["status"], &r[0]["memory_percent"]), (&json!("high load, memory"), &json!(97)));
}

#[tokio::test(flavor = "multi_thread")]
async fn disk_utilisation() {
    let df = "Filesystem     1024-blocks     Used Available Capacity Mounted on\ntmpfs              1624540     2040   1622500       1% /run\n/dev/sda1         41943040 38000000   1000000      97% /\n/dev/loop3           65000    65000         0     100% /snap/core/1\n//nas/share       10485760  1048576   9437184      10% /mnt/my share\n";
    let r = rows(&[("df -P -k", df)], "disk-utilisation").await;
    assert_eq!(r.len(), 4);
    assert_eq!(
        r[0],
        json!({"host": "web01", "mount": "/", "device": "/dev/sda1", "size_gb": 40, "used_percent": 97, "status": "high"})
    );
    assert_eq!((&r[1]["mount"], &r[1]["status"]), (&json!("/mnt/my share"), &json!("ok")));
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_utilisation() {
    let r = rows(&[("cat /proc/meminfo", MEMINFO)], "memory-utilisation").await;
    assert_eq!(
        r[0],
        json!({"host": "web01", "total_mb": 16000, "used_mb": 12000, "used_percent": 75, "swap_total_mb": 2000, "swap_used_mb": 1000, "status": "ok"})
    );
    let old = "MemTotal: 1000 kB\nMemFree: 100 kB\nBuffers: 100 kB\nCached: 300 kB\n";
    let r = rows(&[("cat /proc/meminfo", old)], "memory-utilisation").await;
    assert_eq!((&r[0]["used_percent"], &r[0]["swap_total_mb"]), (&json!(50), &json!(0)));
}

#[tokio::test(flavor = "multi_thread")]
async fn uptime() {
    let r = rows(&[("cat /proc/uptime", "93784.11 180000.00\n")], "uptime").await;
    assert_eq!((&r[0]["uptime"], &r[0]["status"]), (&json!("1 days 02:03"), &json!("ok")));
}

#[tokio::test(flavor = "multi_thread")]
async fn os_inventory() {
    let release = "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nNAME=\"Debian GNU/Linux\"\nVERSION_ID=\"12\"\nID=debian\n";
    let r =
        rows(&[("cat /etc/os-release", release), ("uname -rm", "6.1.0-18-amd64 x86_64\n")], "os-inventory")
            .await;
    assert_eq!(
        r[0],
        json!({"host": "web01", "name": "Debian GNU/Linux", "version": "12", "kernel": "6.1.0-18-amd64", "architecture": "x86_64", "status": "ok"})
    );
    let r = rows(
        &[("cat /etc/os-release", "NAME=\"Arch Linux\"\nID=arch\n"), ("uname -rm", "6.9 x86_64\n")],
        "os-inventory",
    )
    .await;
    assert_eq!((&r[0]["name"], &r[0]["version"]), (&json!("Arch Linux"), &json!("rolling")));
    let quoted = "NAME='Example Linux'\nVERSION_ID=\"1\\\"2\\\\\"\n";
    let r = rows(&[("cat /etc/os-release", quoted), ("uname -rm", "6.9 x86_64\n")], "os-inventory").await;
    assert_eq!((&r[0]["name"], &r[0]["version"]), (&json!("Example Linux"), &json!("1\"2\\")));
}

#[tokio::test(flavor = "multi_thread")]
async fn cpu_information() {
    let lscpu = "Architecture:                       x86_64\nCPU(s):                             8\nVendor ID:                          GenuineIntel\nModel name:                         Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz\nCore(s) per socket:                 4\nSocket(s):                          2\nCPU max MHz:                        3300.0000\n";
    let r = rows(&[("LC_ALL=C lscpu", lscpu)], "cpu-information").await;
    assert_eq!(
        r[0],
        json!({"host": "web01", "model": "Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz", "cpus": 8, "sockets": 2, "cores_per_socket": 4, "max_mhz": 3300, "architecture": "x86_64", "status": "ok"})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn network_interfaces() {
    let ip = "1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever preferred_lft forever\n2: eth0    inet 10.0.0.11/24 brd 10.0.0.255 scope global eth0\\       valid_lft forever preferred_lft forever\n2: eth0    inet6 fe80::5054:ff:fe12:3456/64 scope link \\       valid_lft forever preferred_lft forever\n";
    let r = rows(&[("ip -o addr show", ip)], "network-interfaces").await;
    assert_eq!(r.len(), 4);
    assert_eq!(
        r[0],
        json!({"host": "web01", "interface": "eth0", "family": "IPv4", "address": "10.0.0.11/24", "scope": "global", "status": "ok"})
    );
    assert_eq!((&r[1]["family"], &r[1]["scope"]), (&json!("IPv6"), &json!("link")));
}

#[tokio::test(flavor = "multi_thread")]
async fn service_status() {
    let show = "LoadState=loaded\nActiveState=active\nSubState=running\nUnitFileState=enabled\n";
    let command = "systemctl show --property=LoadState,ActiveState,SubState,UnitFileState -- 'ssh'";
    let r = rows(&[(command, show)], "service-status").await;
    assert_eq!(
        r[0],
        json!({"host": "web01", "status": "active", "detail": "running", "starts_with_system": "enabled", "found": true})
    );
    let world = MockWorld::fleet();
    world.reply("*", &command.replace("ssh", r"example@disk\x2did.service"), Reply::ok(show));
    let r = rows_with(world, "service-status", json!({"service": r"example@disk\x2did.service"})).await;
    assert_eq!(r[0]["status"], "active");
}

#[tokio::test(flavor = "multi_thread")]
async fn names_that_would_change_the_command_are_refused() {
    let bed = bed();
    for (script, params) in [
        ("service-status", json!({"service": "ssh; reboot"})),
        ("service-status", json!({"service": "--now"})),
        ("service-status", json!({"service": r"a\x2"})),
        ("package-inventory", json!({"packages": "curl $(reboot)"})),
        ("package-inventory", json!({"packages": "-e"})),
    ] {
        let r = bed.run(request(script, &["web01"], params)).await;
        assert_eq!(code(&r), "invalid_argument", "{script}");
    }
    assert!(bed.world.log().is_empty());
    // A folder can hold any character, so it is quoted instead.
    bed.run(request("certificate-expiration", &["web01"], json!({"folder": "/a'; reboot; '"}))).await;
    let log = bed.world.log();
    assert!(log.iter().any(|l| l.contains(r"find -L '/a'\''; reboot; '\''' -maxdepth")), "{log:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn certificate_expiration() {
    let out = "notAfter=Mar  3 12:00:00 2020 GMT\t/etc/letsencrypt/live/old/cert.pem\nnotAfter=Jan 10 00:00:00 2099 GMT\t/etc/letsencrypt/live/new site/cert.pem\n";
    let r = rows(&[(CERTIFICATES, out)], "certificate-expiration").await;
    assert_eq!((&r[0]["status"], &r[0]["expires"]), (&json!("expired"), &json!("2020-03-03")));
    assert_eq!((&r[1]["status"], &r[1]["expires"]), (&json!("ok"), &json!("2099-01-10")));
    assert_eq!(r[1]["file"], "/etc/letsencrypt/live/new site/cert.pem");
    let r = rows(&[(CERTIFICATES, "")], "certificate-expiration").await;
    assert_eq!(r[0]["status"], "no certificates found");
    let r = rows(
        &[(CERTIFICATES, "notAfter=Jan 10 00:00:00 2099 GMT\t/a.pem\nmore\n")],
        "certificate-expiration",
    );
    assert_eq!(r.await[1]["status"], "incomplete: only the first 200 files were read");
    let bed = bed();
    bed.run(request("certificate-expiration", &["web01"], json!({"folder": "-delete"}))).await;
    assert!(bed.world.log().iter().any(|l| l.contains("find -L './-delete' ")), "{:?}", bed.world.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn docker_inventory() {
    let command = "docker ps --no-trunc --format '{{json .}}' --all";
    let out = "{\"Command\":\"nginx\",\"ID\":\"abc\",\"Image\":\"nginx:1.27\",\"Names\":\"proxy\",\"Ports\":\"0.0.0.0:80->80/tcp\",\"State\":\"running\",\"Status\":\"Up 3 days\"}\n";
    let r = rows(&[(command, out)], "docker-inventory").await;
    assert_eq!(
        r[0],
        json!({"host": "web01", "container": "proxy", "image": "nginx:1.27", "state": "running", "status": "Up 3 days", "ports": "0.0.0.0:80->80/tcp"})
    );
    let r = rows(&[(command, "")], "docker-inventory").await;
    assert_eq!(r[0]["status"], "no containers");
    // Part of a list isn't a list.
    let world = MockWorld::fleet();
    world.reply("*", command, Reply { truncated: true, ..Reply::ok(out) });
    let bed = with(Options { world, ..Options::default() });
    assert_eq!(bed.ok(request("docker-inventory", &["web01"], json!({}))).await["failed"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn proxmox_nodes() {
    let out = r#"[{"cpu":0.0312,"disk":1,"id":"node/pve2","level":"","maxcpu":16,"maxmem":68719476736,"mem":34359738368,"node":"pve2","status":"online","type":"node","uptime":864000},{"node":"pve1","status":"offline","type":"node","id":"node/pve1"}]"#;
    let r = rows(&[("pvesh get /nodes --output-format json", out)], "proxmox-nodes").await;
    assert_eq!(r[0], json!({"host": "web01", "node": "pve1", "status": "offline"}));
    assert_eq!(
        r[1],
        json!({"host": "web01", "node": "pve2", "status": "online", "cpu_percent": 3, "cpus": 16, "memory_percent": 50, "memory_gb": 64, "uptime_days": 10})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn network_device_versions() {
    let ios = "Cisco IOS Software, C2960 Software (C2960-LANBASEK9-M), Version 15.0(2)SE11, RELEASE SOFTWARE (fc3)\r\nsw01 uptime is 2 years, 3 weeks\r\ncisco WS-C2960-24TT-L (PowerPC405) processor (revision D0) with 65536K bytes of memory.\r\n";
    let xe = "Cisco IOS XE Software, Version 17.09.04a\nCisco IOS Software [Cupertino], Catalyst L3 Switch Software (CAT9K_IOSXE), Version 17.9.4a, RELEASE SOFTWARE (fc3)\ncore uptime is 10 weeks\ncisco C9300-48P (X86) processor with 1331521K/6147K bytes of memory.\n";
    let nxos = "Cisco Nexus Operating System (NX-OS) Software\nSoftware\n  NXOS: version 9.3(10)\nHardware\n  cisco Nexus9000 C93180YC-EX chassis\nKernel uptime is 12 day(s), 1 hour(s)\n";
    let eos = "Arista DCS-7050TX-64-R\nHardware version: 01.02\n\nSoftware image version: 4.28.3M\nUptime: 5 weeks, 2 days\n";
    let junos = "Hostname: edge\nModel: ex2300-24t\nJunos: 21.4R3.15\nJUNOS OS Kernel 32-bit\n";
    let expected = [
        (ios, "Cisco IOS", "15.0(2)SE11", "WS-C2960-24TT-L"),
        (xe, "Cisco IOS XE", "17.09.04a", "C9300-48P"),
        (nxos, "Cisco NX-OS", "9.3(10)", "Nexus9000 C93180YC-EX"),
        (eos, "Arista EOS", "4.28.3M", "DCS-7050TX-64-R"),
        (junos, "Juniper Junos", "21.4R3.15", "ex2300-24t"),
    ];
    for (out, system, version, model) in expected {
        let r = rows(&[("show version", out)], "network-device-versions").await;
        assert_eq!(
            (&r[0]["system"], &r[0]["version"], &r[0]["model"]),
            (&json!(system), &json!(version), &json!(model)),
            "{:?}",
            r[0]
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_latency() {
    let r = rows(&[("true", "")], "ssh-latency").await;
    assert_eq!(r.len(), 2);
    for row in r {
        assert_eq!(row["status"], "ok");
        let of = |k: &str| row[k].as_f64().unwrap();
        assert!(
            of("best_ms") <= of("round_trip_ms")
                && of("round_trip_ms") <= of("worst_ms")
                && of("connect_ms") >= 0.0
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mounted_filesystems() {
    let mounts = "sysfs /sys sysfs rw,nosuid 0 0\n/dev/sda1 / ext4 rw,relatime,errors=remount-ro 0 0\n/dev/sr0 /media/my\\040disc iso9660 ro,nosuid 0 0\n/dev/loop0 /snap/core squashfs ro 0 0\n";
    let r = rows(&[("cat /proc/mounts", mounts)], "mounted-filesystems").await;
    assert_eq!(r.len(), 6);
    assert_eq!(r[2]["type"], "squashfs");
    assert_eq!(
        r[0],
        json!({"host": "web01", "mount": "/", "device": "/dev/sda1", "type": "ext4", "access": "read-write", "status": "ok"})
    );
    assert_eq!((&r[1]["mount"], &r[1]["access"]), (&json!("/media/my disc"), &json!("read-only")));
}

#[tokio::test(flavor = "multi_thread")]
async fn time_comparison() {
    let world = MockWorld::fleet();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let date = "date '+%s %z %Z %Y-%m-%dT%H:%M:%S'";
    world.reply("web01", date, Reply::ok(&format!("{now} +0000 UTC 2026-01-01T00:00:00\n")));
    world.reply("web02", date, Reply::ok(&format!("{} +0100 CET 2026-01-01T02:00:00\n", now + 3600)));
    let zone = "timedatectl show --property=Timezone,NTPSynchronized";
    world.reply("web01", zone, Reply::ok("Timezone=Etc/UTC\nNTPSynchronized=yes\n"));
    let r = rows_with(world, "time-comparison", json!({"tolerance": 60})).await;
    assert_eq!(
        (&r[0]["zone"], &r[0]["synchronised"], &r[0]["status"]),
        (&json!("Etc/UTC"), &json!("yes"), &json!("ok"))
    );
    assert_eq!((&r[1]["zone"], &r[1]["synchronised"]), (&json!("CET"), &json!("unknown")));
    assert_eq!(r[1]["status"], "clock is off");
    assert!((3540..=3660).contains(&(r[1]["seconds_off"].as_f64().unwrap() as i64)), "{}", r[1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_services() {
    let command = "systemctl list-units --state=failed --no-legend --plain --no-pager";
    let out = "nginx.service loaded failed failed A high performance web server\n● backup.service loaded failed failed Nightly backup\n";
    let r = rows(&[(command, out)], "failed-services").await;
    assert_eq!(
        r[0],
        json!({"host": "web01", "unit": "nginx.service", "description": "A high performance web server", "status": "failed"})
    );
    assert_eq!(r[1]["unit"], "backup.service");
    let r = rows(&[(command, "")], "failed-services").await;
    assert_eq!(r[0], json!({"host": "web01", "status": "ok"}));
}

#[tokio::test(flavor = "multi_thread")]
async fn package_inventory() {
    let outputs = [
        // Removed, but not its configuration.
        (
            "dpkg",
            "dpkg\nopenssl 3.0.11-1~deb12u2 ii \nopenssh-server 1:9.2p1-2 rc \ncurl 7.88.1-10+deb12u5 hi \n",
            "3.0.11-1~deb12u2",
        ),
        (
            "rpm",
            "rpm\nopenssl 3.0.7-27.el9\npackage openssh-server is not installed\ncurl 7.76.1-29.el9\n",
            "3.0.7-27.el9",
        ),
        ("pacman", "pacman\nopenssl 3.3.1-1\ncurl 8.8.0-1\n", "3.3.1-1"),
        ("apk", "apk\nopenssl-3.1.4-r5\ncurl-8.5.0-r0\n", "3.1.4-r5"),
    ];
    for (manager, out, version) in outputs {
        let r = rows(&[(PACKAGES, out)], "package-inventory").await;
        assert_eq!(
            r[0],
            json!({"host": "web01", "package": "openssl", "version": version, "status": "installed", "manager": manager})
        );
        assert_eq!(
            (&r[1]["package"], &r[1]["status"]),
            (&json!("openssh-server"), &json!("not installed")),
            "{manager}"
        );
        assert_eq!(r[2]["status"], "installed", "{manager}");
    }
    let world = MockWorld::fleet();
    let command = PACKAGES.replace("openssl openssh-server curl", "xf86-video xf86-video-3dfx");
    world.reply("*", &command, Reply::ok("apk\nxf86-video-3dfx-1.0-r0\n"));
    let r = rows_with(world, "package-inventory", json!({"packages": "xf86-video xf86-video-3dfx"})).await;
    assert_eq!((&r[0]["status"], &r[1]["version"]), (&json!("not installed"), &json!("1.0-r0")));
}

#[tokio::test(flavor = "multi_thread")]
async fn compare_configuration() {
    let world = MockWorld::fleet();
    let path = "/etc/ssh/sshd_config";
    world.put_file("web01", path, b"# base\nPort 22\nPermitRootLogin no\nUsePAM yes\n");
    world.put_file("web02", path, b"Port 22\n\nPermitRootLogin yes\nUsePAM yes\nX11Forwarding no\n");
    world.put_file("dev01", path, b"Port 22\nPermitRootLogin no\n# other comment\nUsePAM yes  \n");
    world.unreachable("db01");
    let bed = with(Options { world, ..Options::default() });
    let result = bed
        .ok(request("compare-configuration", &["web01", "web02", "dev01", "db01", "sw01"], json!({})))
        .await;
    assert_eq!(
        (&result["compared_with"], &result["different"], &result["failed"]),
        (&json!("web01"), &json!(1), &json!(2))
    );
    let rows = &result["rows"];
    assert_eq!(
        rows[1],
        json!({"host": "web02", "status": "different", "lines": 4, "only_here": 2, "missing_here": 1, "first_difference": 3})
    );
    assert_eq!(rows[2]["status"], "same");
    assert_eq!(rows[3]["status"], "failed: connection.failed");
    assert_eq!(rows[4]["status"], "failed: not_found");
    // What the file holds never reaches the report.
    assert!(!result.to_string().contains("PermitRootLogin"));
    assert_eq!(bed.world.open_channels(), 0);
    assert!(bed.world.log().iter().all(|l| l.starts_with("connect ") || l.starts_with("close ")));
}

#[tokio::test(flavor = "multi_thread")]
async fn compare_file_checksum() {
    let world = MockWorld::fleet();
    world.put_file("web01", "/etc/hosts", b"old\n");
    world.put_file("web02", "/etc/hosts", b"abc");
    world.put_file("dev01", "/etc/hosts", b"abc");
    world.unreachable("db01");
    let bed = with(Options { world, ..Options::default() });
    let result =
        bed.ok(request("compare-file-checksum", &["web01", "web02", "dev01", "db01"], json!({}))).await;
    assert_eq!((&result["versions"], &result["failed"]), (&json!(2), &json!(1)));
    let rows = &result["rows"];
    assert_eq!(
        (&rows[0]["status"], &rows[1]["status"], &rows[2]["status"]),
        (&json!("different"), &json!("same"), &json!("same"))
    );
    assert_eq!(rows[1]["sha256"], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(rows[1]["size"], 3);
    assert_eq!(bed.world.open_channels(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn host_inventory_export() {
    let bed = bed();
    for (format, has) in [
        ("csv", "web01,10.0.0.11,ssh,Production"),
        ("json", "\"address\""),
        ("markdown", "| web01 |"),
        ("html", "<td>web01</td>"),
    ] {
        let path = bed.folder.path(&format!("hosts.{format}"));
        let mut q = request("host-inventory-export", &[], json!({"format": format, "path": path}));
        q.local_write = vec![bed.folder.path("")];
        let result = bed.ok(q).await;
        assert_eq!(result["hosts"], 5);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains(has), "{format}: {saved}");
    }
    let path = bed.folder.path("dev.csv");
    let mut q = request("host-inventory-export", &[], json!({"group": "Development", "path": path}));
    q.local_write = vec![bed.folder.path("")];
    let result = bed.ok(q).await;
    assert_eq!(result["hosts"], 1);
    assert!(bed.world.log().iter().all(|l| !l.starts_with("connect")));
    // A file that is there already isn't replaced.
    let mut q = request("host-inventory-export", &[], json!({"path": path}));
    q.local_write = vec![bed.folder.path("")];
    assert_eq!(code(&bed.run(q).await), "file.exists");
    // Nor is one saved where nobody said it may go.
    let r =
        bed.run(request("host-inventory-export", &[], json!({"path": bed.folder.path("other.csv")}))).await;
    assert_eq!(code(&r), "permission.denied");
    assert!(!bed.folder.path("other.csv").exists());
}
