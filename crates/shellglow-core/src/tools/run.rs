// SPDX-License-Identifier: GPL-3.0-only
//! Runs a tool by name and gives back text a person can read.

use super::{
    Cancel, Platform, SystemRunner, blocking, convert, details, dns, duplicates, httping, hwinfo, listports,
    netscan, ping, portscan, processes, scanprofile, search, subnet, textdiff, whois, wol,
};
use crate::fs::{EntryKind, FileSystem};
use crate::settings::Settings;
use crate::transfer::diff::{self, CaseMode, CompareOptions, ComparedEntry, Criteria, Status, SymlinkPolicy};
use crate::transfer::local::LocalFs;
use crate::{Error, Result, monitor};
use std::fmt::Write;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// The range a port scan starts with.
pub const DEFAULT_PORTS: &str = "1-65535";

/// The policy key that can turn a tool off, when it has one.
pub fn policy_key(tool: &str) -> Option<&'static str> {
    match tool {
        "ports" => Some("tools.port_scanner"),
        "network" => Some("tools.network_scanner"),
        "wake" => Some("tools.wake_on_lan"),
        _ => None,
    }
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

/// A place and a path in it.
pub type Spot<'a> = (&'a dyn FileSystem, &'a str);

/// The most a file may hold to be compared as text.
const MAX_TEXT: usize = 16 << 20;

async fn read_text((fs, path): Spot<'_>) -> Result<String> {
    let mut all = Vec::new();
    loop {
        let part = fs.read(path, all.len() as u64, 256 * 1024).await?;
        if part.is_empty() {
            break;
        }
        all.extend(part);
        if all.len() > MAX_TEXT {
            return Err(Error::Invalid(format!("{path} is too big to compare as text")));
        }
    }
    Ok(crate::import::decode_text(&all).to_string())
}

/// What differs between two text files, wherever each of them is.
pub async fn compare_files(left: Spot<'_>, right: Spot<'_>) -> Result<String> {
    compare_files_until(left, right, &Cancel::new()).await
}

/// [`compare_files`], giving up as soon as `cancel` is pressed. The comparison runs off the async threads.
pub async fn compare_files_until(left: Spot<'_>, right: Spot<'_>, cancel: &Cancel) -> Result<String> {
    let (a, b) = cancel.guard(async { tokio::try_join!(read_text(left), read_text(right)) }).await??;
    let name = |(fs, path): Spot<'_>| format!("{}: {path}", fs.label());
    let (left, right, stop) = (name(left), name(right), cancel.clone());
    let work = blocking(move || {
        let d = textdiff::diff_until(&a, &b, Default::default(), &stop)?;
        Ok(if d.is_same() {
            "=\n".into()
        } else if d.rough {
            // Past its budget the comparison is coarser: say so before the person trusts every line of it.
            let note = "Note: these files differ too much to match line by line everywhere; \
                        some changes are shown as bigger blocks than they really are.\n\n";
            format!("{note}{}", textdiff::unified(&d, &left, &right, 3))
        } else {
            textdiff::unified(&d, &left, &right, 3)
        })
    });
    cancel.guard(work).await?
}

/// What differs between two folders, wherever each of them is, one line for each name: `≠` different, `←` or
/// `→` on that side only, `?` not compared. Contents decide, never dates. Links are not followed, and a folder on
/// one side only is one line.
pub async fn compare_folders(left: Spot<'_>, right: Spot<'_>, cancel: &Cancel) -> Result<String> {
    let options = CompareOptions {
        criteria: Criteria { size: true, timestamp: false, checksum: false, content: true },
        symlinks: SymlinkPolicy::AsLinks,
        case: CaseMode::Sensitive,
        look_into_one_sided: false,
        ..CompareOptions::default()
    };
    let (found, summary) = diff::compare(left.0, left.1, right.0, right.1, &options, cancel).await?;
    if summary.cancelled {
        return Err(Error::Cancelled);
    }
    let mut out = String::new();
    for e in &found {
        if let Some(mark) = mark(e)? {
            let _ = writeln!(out, "{mark}  {}", e.path);
        }
    }
    if out.is_empty() {
        out.push_str("=\n");
    }
    Ok(out)
}

/// How a name is marked, or `None` when it is the same on both sides.
fn mark(e: &ComparedEntry) -> Result<Option<&'static str>> {
    let (left, right) = match (&e.left, &e.right) {
        (Some(left), Some(right)) => (left, right),
        (Some(_), None) => return Ok(Some("←")),
        (None, Some(_)) => return Ok(Some("→")),
        // A folder that could not be listed.
        (None, None) => return Ok(Some("?")),
    };
    Ok(match (left.kind, right.kind) {
        // The comparison goes into every folder that is on both sides, unless there are too many levels.
        (EntryKind::Folder, EntryKind::Folder) => {
            return Err(Error::Invalid(e.detail.clone().unwrap_or_else(|| "the folders go too deep".into())));
        }
        (EntryKind::Link, EntryKind::Link) => Some("?"),
        (a, b) if a != b => Some("≠"),
        _ if e.status == Status::Identical => None,
        _ if e.status == Status::DifferentContent || left.size != right.size => Some("≠"),
        _ => Some("?"),
    })
}

/// Run a tool the way the settings allow: a tool that policy turned off is refused.
pub async fn run_allowed(
    tool: &str,
    a: &str,
    b: &str,
    settings: &Settings,
    cancel: &Cancel,
) -> Result<String> {
    run_allowed_with(tool, a, b, settings, cancel, None).await
}

/// [`run_allowed`], telling `progress` how far a long tool (the network scan) has got.
pub async fn run_allowed_with(
    tool: &str,
    a: &str,
    b: &str,
    settings: &Settings,
    cancel: &Cancel,
    progress: Option<Progress>,
) -> Result<String> {
    if let Some(key) = policy_key(tool)
        && !settings.bool(key)
    {
        return Err(Error::Denied(format!("{tool} is turned off by policy")));
    }
    cancel.guard(run_now(tool, a, b, cancel, progress)).await?
}

/// Where a long tool tells how far it has got.
pub type Progress = tokio::sync::mpsc::UnboundedSender<scanprofile::Step>;

/// Run a tool. `a` and `b` are its one or two inputs. This does not look at policy: front ends use
/// [`run_allowed`] (or `Core::run_tool`).
pub async fn run(tool: &str, a: &str, b: &str, cancel: &Cancel) -> Result<String> {
    cancel.guard(run_now(tool, a, b, cancel, None)).await?
}

async fn run_now(
    tool: &str,
    a: &str,
    b: &str,
    cancel: &Cancel,
    progress: Option<Progress>,
) -> Result<String> {
    let (a, b) = if matches!(tool, "diff" | "folders") { (a, b) } else { (a.trim(), b.trim()) };
    let mut out = String::new();
    let runner = SystemRunner::default();
    let here = Platform::current();
    // Writing to a String can't fail, so results of `write!` are dropped on purpose.
    match tool {
        "ports" => {
            let ports = portscan::parse_ports(if b.is_empty() { DEFAULT_PORTS } else { b })?;
            let options = portscan::ScanOptions { ports, ..Default::default() };
            let r = portscan::scan(a, &options, cancel, None).await?;
            let _ = writeln!(out, "{}  ({:.1} s)", r.address, r.elapsed.as_secs_f32());
            let _ = writeln!(out, "{} open, {} closed, {} silent", r.open.len(), r.closed, r.filtered);
            if let Some(trouble) = &r.trouble {
                let _ = writeln!(out, "{} not tried: {trouble}", r.untried);
            }
            let _ = writeln!(out);
            for p in r.open {
                let _ = writeln!(out, "{:>5}  {:<16} {}", p.port, p.service.unwrap_or(""), ms(p.latency));
            }
        }
        "network" => {
            // `b` is the kind of scan (`ping`, `fast`, `regular`, `intense`); nothing means regular.
            let profile = scanprofile::Profile::parse(b)?;
            let targets = netscan::parse_targets(a)?;
            let arp = netscan::SystemArp { runner: Arc::new(SystemRunner::default()), platform: here };
            let ping = SystemRunner { timeout: Duration::from_secs(5) };
            let echo: Arc<dyn netscan::Echo> =
                Arc::new(netscan::SystemPing { runner: Arc::new(ping), platform: here });
            let plan = scanprofile::Plan::of(profile);
            let r =
                scanprofile::scan_network(&targets, profile, &plan, Some(echo), Some(&arp), cancel, progress)
                    .await?;
            out = scanprofile::describe(&r);
        }
        "ping" => {
            let port =
                if b.is_empty() { 443 } else { b.parse().map_err(|_| Error::Invalid("the port".into()))? };
            let options = ping::PingOptions { port, ..Default::default() };
            let (ip, s) = ping::ping(a, &options, cancel, None).await?;
            let _ = writeln!(out, "{ip} port {port}: {} of {} answered", s.received, s.sent);
            let _ = writeln!(out, "fastest {}, average {}, slowest {}", ms(s.min), ms(s.average), ms(s.max));
        }
        "dns" => {
            for ip in dns::addresses(a).await.unwrap_or_default() {
                let _ = writeln!(out, "{ip}");
            }
            let server = dns::system_servers(&runner, here).await.ok().and_then(|s| s.into_iter().next());
            if let Some(server) = server {
                use dns::RecordType as R;
                let r = dns::Resolver::new(server);
                let (name, kinds) = match a.parse() {
                    Ok(ip) => (dns::reverse_name(ip), vec![R::Ptr]),
                    Err(_) => (a.to_string(), vec![R::Cname, R::Mx, R::Ns, R::Txt, R::Soa]),
                };
                for k in kinds {
                    for x in r.query(&name, k).await.unwrap_or_default() {
                        let _ = writeln!(out, "{:<6} {:<8} {}", k.name(), x.ttl, x.value);
                    }
                }
            }
            if out.is_empty() {
                return Err(Error::NotFound(a.into()));
            }
        }
        "http" => {
            let address: httping::Address = a.parse()?;
            for _ in 0..4 {
                cancel.check()?;
                let t = httping::measure(&address, Duration::from_secs(10)).await?;
                let status = t.status.map(|s| s.to_string()).unwrap_or_default();
                let first = t.first_byte.map(ms).unwrap_or_default();
                let _ = writeln!(
                    out,
                    "{status}  lookup {}, connect {}, first byte {first}, total {}",
                    ms(t.lookup),
                    ms(t.connect),
                    ms(t.total)
                );
            }
        }
        "whois" => {
            for w in whois::lookup(a, &Default::default(), cancel).await? {
                let _ = writeln!(out, "# {}\n{}", w.server, w.text.replace('\r', ""));
            }
        }
        "wake" => {
            let mac: wol::Mac = a.parse()?;
            let to = if b.is_empty() { "255.255.255.255" } else { b };
            let to: SocketAddr =
                format!("{to}:9").parse().map_err(|_| Error::Invalid("the broadcast address".into()))?;
            wol::wake(mac, None, to).await?;
            let _ = writeln!(out, "{mac} → {to}");
        }
        "subnet" => {
            for (name, value) in subnet::lines(&subnet::parse_with_mask(a, b)?) {
                let _ = writeln!(out, "{name:<24}{value}");
            }
        }
        "listen" => {
            for s in listports::list(&runner, here).await? {
                let state = s.state.map(|x| format!("{x:?}")).unwrap_or_default();
                let remote = s.remote.map(|r| r.to_string()).unwrap_or_default();
                let pid = s.pid.map(|p| p.to_string()).unwrap_or_default();
                let _ = writeln!(
                    out,
                    "{:<5} {:<28} {:<28} {:<12} {pid}",
                    format!("{:?}", s.proto),
                    s.local.to_string(),
                    remote,
                    state
                );
            }
        }
        "processes" => {
            let want = a.to_lowercase();
            for p in processes::list(&runner, here).await? {
                if p.name.to_lowercase().contains(&want) {
                    let memory = p.memory.map(|m| monitor::human(m as f64)).unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "{:>7}  {:<32} {:>10}  {}",
                        p.pid,
                        p.name,
                        memory,
                        p.user.unwrap_or_default()
                    );
                }
            }
        }
        "system" => {
            let s = hwinfo::summary(&runner, here).await?;
            let memory = s.memory_total.map(|m| monitor::human(m as f64)).unwrap_or_default();
            let d = details::details(&runner, here).await;
            let cores = s.cores.map(|c| format!(" ({c} threads)")).unwrap_or_default();
            let cpu = d.cpu.first().cloned().unwrap_or_else(|| format!("{}{cores}", s.cpu));
            let free =
                s.memory_free.map(|m| format!(", {} free", monitor::human(m as f64))).unwrap_or_default();
            let up = s.uptime_secs.or(d.uptime_secs).map(monitor::duration).unwrap_or_default();
            for (name, value) in [
                ("Name", s.host),
                ("System", format!("{} {}", s.os, s.kernel)),
                ("Machine", s.machine),
                ("Processor", cpu),
                ("Memory", format!("{memory}{free}")),
                ("Running for", up),
            ] {
                if !value.trim().is_empty() {
                    let _ = writeln!(out, "{name:<12}{value}");
                }
            }
            out.push_str(&d.text());
        }
        "diff" => {
            let fs = LocalFs::new();
            let (l, r) = (crate::transfer::local::with_slashes(a), crate::transfer::local::with_slashes(b));
            out = compare_files_until((&fs, &l), (&fs, &r), cancel).await?;
        }
        "folders" => {
            let fs = LocalFs::new();
            let (l, r) = (crate::transfer::local::with_slashes(a), crate::transfer::local::with_slashes(b));
            out = compare_folders((&fs, &l), (&fs, &r), cancel).await?;
        }
        "duplicates" => {
            for set in duplicates::find(vec![a.into()], Default::default(), cancel.clone()).await? {
                let _ = writeln!(out, "{}", monitor::human(set.size as f64));
                for f in set.files {
                    let _ = writeln!(out, "    {}", f.display());
                }
            }
        }
        "search" => {
            let q =
                search::Query { pattern: b.into(), regex: false, case_sensitive: false, whole_word: false };
            for m in search::find_in_files(a.into(), q, Default::default(), cancel.clone()).await? {
                let _ = writeln!(out, "{}:{}  {}", m.path.display(), m.line, m.text.trim());
            }
        }
        "convert" => {
            let d = a.as_bytes();
            let _ = writeln!(out, "base64     {}", convert::base64_encode(d, false));
            if let Ok(x) = convert::base64_decode(a) {
                let _ = writeln!(out, "           ← {}", String::from_utf8_lossy(&x));
            }
            let _ = writeln!(out, "hex        {}", convert::hex_encode(d));
            let _ = writeln!(out, "url        {}", convert::url_encode(a));
            for (n, k) in [
                ("md5", convert::Checksum::Md5),
                ("sha1", convert::Checksum::Sha1),
                ("sha256", convert::Checksum::Sha256),
            ] {
                let _ = writeln!(out, "{n:<10} {}", convert::checksum(k, d));
            }
            let _ = writeln!(out, "uuid       {}", convert::uuid_random()?);
        }
        other => return Err(Error::NotFound(other.into())),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::testing::MemFs;

    async fn folders(left: &MemFs, right: &MemFs) -> Result<String> {
        compare_folders((left, "/a"), (right, "/b/"), &Cancel::new()).await
    }

    #[tokio::test]
    async fn every_difference_between_two_folders_has_its_mark() {
        let (left, right) = (MemFs::new("left"), MemFs::new("right"));
        for (path, text) in [
            ("same", "hello world"),
            ("edited", "aaaa"),
            ("longer", "aaaa"),
            ("empty", ""),
            ("sub/deep/same", "x"),
            ("sub/deep/edited", "x"),
            ("sub/gone", "x"),
            ("old/one/two", "1"),
            ("kind", "file"),
            ("locked/x", "1"),
            ("Case", "1"),
            (".hidden", "1"),
        ] {
            left.put(&format!("/a/{path}"), text.as_bytes(), 100);
        }
        // The dates differ everywhere, which doesn't count.
        for (path, text) in [
            ("same", "hello world"),
            ("edited", "aaab"),
            ("longer", "aaaaa"),
            ("empty", ""),
            ("sub/deep/same", "x"),
            ("sub/deep/edited", "y"),
            ("sub/new", "x"),
            ("kind/inside", "folder"),
            ("locked/x", "2"),
            ("case", "1"),
            (".hidden", "2"),
        ] {
            right.put(&format!("/b/{path}"), text.as_bytes(), 900);
        }
        left.link("/a/link", "/a/same");
        right.link("/b/link", "/b/same");
        left.link("/a/half", "/a/same");
        right.put("/b/half", b"hello world", 1);
        left.link("/a/lone link", "/a/same");
        right.refuse_list("/b/locked");
        let found = folders(&left, &right).await.unwrap();
        assert_eq!(
            found.lines().collect::<Vec<_>>(),
            [
                "≠  .hidden",
                "←  Case",
                "→  case",
                "≠  edited",
                "≠  half",
                "≠  kind",
                "?  link",
                "?  locked",
                "←  lone link",
                "≠  longer",
                "←  old",
                "≠  sub/deep/edited",
                "←  sub/gone",
                "→  sub/new",
            ]
        );
        let same = compare_folders((&left, "/a/sub"), (&left, "/a/sub"), &Cancel::new()).await.unwrap();
        assert_eq!(same, "=\n");
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_not_called_different() {
        let (left, right) = (MemFs::new("left"), MemFs::new("right"));
        for (path, l, r) in [("same size", "abc", "abc"), ("sizes", "abc", "abcd")] {
            left.put(&format!("/a/{path}"), l.as_bytes(), 1);
            right.put(&format!("/b/{path}"), r.as_bytes(), 1);
        }
        left.fail_reads_after(Some(0));
        assert_eq!(folders(&left, &right).await.unwrap(), "?  same size\n≠  sizes\n");
    }

    #[tokio::test]
    async fn a_folder_on_one_side_is_not_looked_into() {
        let (left, right) = (MemFs::new("left"), MemFs::new("right"));
        left.put("/a/only/inside/x", b"1", 1);
        left.refuse_list("/a/only");
        right.put("/b/empty/x", b"1", 1);
        right.remove("/b/empty/x", false).await.unwrap();
        assert_eq!(folders(&left, &right).await.unwrap(), "→  empty\n←  only\n");
    }

    #[tokio::test]
    async fn comparing_folders_fails_for_a_missing_one_a_cancelled_one_and_one_too_deep() {
        let one = MemFs::new("one");
        one.put("/a/x", b"1", 1);
        assert!(matches!(folders(&one, &one).await, Err(Error::NotFound(_))));
        let cancel = Cancel::new();
        cancel.cancel();
        assert!(matches!(compare_folders((&one, "/a"), (&one, "/a"), &cancel).await, Err(Error::Cancelled)));
        let deep = MemFs::new("deep");
        deep.put(&format!("/a{}/x", "/d".repeat(200)), b"1", 1);
        let got = compare_folders((&deep, "/a"), (&deep, "/a"), &Cancel::new()).await;
        assert!(matches!(got, Err(Error::Invalid(_))), "{got:?}");
    }

    #[tokio::test]
    async fn tools_run_by_name() {
        let c = Cancel::new();
        let s = run("subnet", "10.0.0.0/22", "", &c).await.unwrap();
        assert!(s.contains("255.255.252.0") && s.contains("1022"), "{s}");
        assert!(run("convert", "hi", "", &c).await.unwrap().contains("aGk="));
        assert!(run("nothing", "", "", &c).await.is_err());
        assert!(run("wake", "not a mac", "", &c).await.is_err());
    }
    #[tokio::test]
    async fn a_port_scan_finds_an_open_port() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let s = run("ports", "127.0.0.1", &port.to_string(), &Cancel::new()).await.unwrap();
        assert!(s.contains("1 open"), "{s}");
    }
    #[tokio::test]
    async fn a_tool_turned_off_is_refused_by_core() {
        use shellglow_policy::{Policy, Value};
        let settings = Settings::load(&crate::store::Store::memory().unwrap(), Policy::default()).unwrap();
        let c = Cancel::new();
        assert!(run_allowed("subnet", "10.0.0.0/30", "", &settings, &c).await.is_ok());
        for (tool, key) in [("ports", "tools.port_scanner"), ("network", "tools.network_scanner")] {
            settings.set(key, Value::Bool(false)).unwrap();
            let refused = run_allowed(tool, "127.0.0.1", "1", &settings, &c).await;
            assert!(matches!(refused, Err(Error::Denied(_))), "{tool}: {refused:?}");
        }
    }

    #[tokio::test]
    async fn a_cancelled_tool_stops() {
        let c = Cancel::new();
        c.cancel();
        assert!(matches!(run("ports", "127.0.0.1", "1-65535", &c).await, Err(Error::Cancelled)));
        let folder = crate::tools::testing::Folder::new();
        let (l, r) = (folder.write("l.txt", "a\n"), folder.write("r.txt", "b\n"));
        let (l, r) = (l.to_string_lossy().replace('\\', "/"), r.to_string_lossy().replace('\\', "/"));
        let fs = LocalFs::new();
        assert!(compare_files_until((&fs, &l), (&fs, &r), &Cancel::new()).await.unwrap().contains("+b"));
        assert!(matches!(compare_files_until((&fs, &l), (&fs, &r), &c).await, Err(Error::Cancelled)));
    }

    #[test]
    fn scanners_have_policy_switches() {
        assert_eq!(policy_key("ports"), Some("tools.port_scanner"));
        assert_eq!(policy_key("subnet"), None);
        assert_eq!(super::super::portscan::parse_ports(DEFAULT_PORTS).unwrap().len(), 65_535);
    }
}
