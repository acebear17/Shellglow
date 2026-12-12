// SPDX-License-Identifier: GPL-3.0-only
//! FTP against an in-process server.

use super::listing::{compact_time, parse_list, unix_time};
use super::*;
use crate::fs::EntryKind;
use crate::transfer::net::direct_dial;
use crate::transfer::testing::{test_tls, test_tls_acceptor};
use std::collections::BTreeMap;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
struct Disk {
    files: BTreeMap<String, (Vec<u8>, i64)>,
    folders: Vec<String>,
    log: Vec<String>,
    /// Close the control connection instead of answering the next command with this verb.
    drop_on: Option<&'static str>,
    /// Stop sending a file after this many bytes, once.
    cut_after: Option<usize>,
    /// Listings to end without TLS's goodbye, and where to cut the next of them.
    rude: u32,
    cut_listing: Option<usize>,
    /// Renaming to a name that is taken is refused, as some servers do.
    no_replace: bool,
    /// Renamings to this name to refuse whatever is there.
    refuse_name: Option<(&'static str, u32)>,
    /// Names that begin with a dot are refused for writing.
    no_hidden: bool,
}

#[derive(Clone, Copy)]
struct Options {
    mlsd: bool,
    epsv: bool,
    dos: bool,
    tls: Option<FtpSecurity>,
}

const ALL: Options = Options { mlsd: true, epsv: true, dos: false, tls: None };

struct Server {
    disk: Arc<Mutex<Disk>>,
    port: u16,
    options: Options,
}

fn lock(d: &Mutex<Disk>) -> MutexGuard<'_, Disk> {
    d.lock().unwrap()
}

impl Server {
    async fn start(options: Options) -> Self {
        let disk = Arc::new(Mutex::new(Disk::default()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = disk.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let shared = shared.clone();
                tokio::spawn(async move {
                    let _ = serve(socket, shared, options).await;
                });
            }
        });
        Self { disk, port, options }
    }
    fn put(&self, path: &str, data: &[u8]) {
        lock(&self.disk).files.insert(path.into(), (data.to_vec(), 0));
    }
    fn get(&self, path: &str) -> Vec<u8> {
        lock(&self.disk).files[path].0.clone()
    }
    fn log(&self) -> Vec<String> {
        lock(&self.disk).log.clone()
    }
    async fn try_client(&self, trust: bool, change: impl Fn(&mut FtpConfig)) -> Result<FtpFs> {
        let security = self.options.tls.unwrap_or(FtpSecurity::Plain);
        let mut config = FtpConfig::new("localhost", self.port, "jo", Secret::new("pw"), security);
        config.timeout = Duration::from_secs(5);
        change(&mut config);
        // "localhost" can mean IPv6 first, which is slow to refuse on some systems.
        let dial: Dial = Arc::new(|_, port| direct_dial()("127.0.0.1".into(), port));
        // 28 February 2024, noon.
        FtpFs::connect(config, dial, test_tls(trust), Arc::new(|| 1_709_121_600)).await
    }
    async fn client(&self) -> FtpFs {
        self.try_client(true, |_| {}).await.unwrap()
    }
}

async fn serve(socket: TcpStream, disk: Arc<Mutex<Disk>>, o: Options) -> Result<()> {
    let acceptor = test_tls_acceptor();
    let mut stream: BoxStream = Box::new(socket);
    if o.tls == Some(FtpSecurity::ImplicitTls) {
        stream = Box::new(acceptor.accept(stream).await?);
    }
    let mut control = BufReader::new(stream);
    control.write_all(b"220-Welcome\r\n friend\r\n220 ready\r\n").await?;
    let mut data: Option<TcpListener> = None;
    let (mut protected, mut ascii) = (false, false);
    let mut rest = 0usize;
    let mut from = String::new();
    let mut cwd = "/".to_string();
    loop {
        control.flush().await?;
        let mut line = String::new();
        if control.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let line = line.trim_end().to_string();
        let (verb, arg) = line.split_once(' ').unwrap_or((&line, ""));
        let arg = arg.to_string();
        {
            let mut d = lock(&disk);
            d.log.push(line.clone());
            if d.drop_on.is_some_and(|v| v == verb) {
                d.drop_on = None;
                return Ok(());
            }
        }
        let mut say = String::from("200 ok");
        match verb {
            "AUTH" if o.tls != Some(FtpSecurity::ExplicitTls) => say = "502 no TLS here".into(),
            "AUTH" => {
                control.write_all(b"234 go\r\n").await?;
                control.flush().await?;
                let inner: BoxStream = Box::new(acceptor.accept(control.into_inner()).await?);
                control = BufReader::new(inner);
                continue;
            }
            "USER" => say = "331 password?".into(),
            "PASS" if arg != "pw" => say = "530 wrong password".into(),
            "PASS" => say = "230 hello".into(),
            "PROT" => protected = arg == "P",
            "FEAT" => {
                let mlst = if o.mlsd { " MLST type*;size*;modify*;\r\n" } else { "" };
                say = format!("211-Features\r\n{mlst} UTF8\r\n REST STREAM\r\n211 end");
            }
            "SYST" => say = if o.dos { "215 Windows_NT" } else { "215 UNIX Type: L8" }.into(),
            "PWD" => say = "257 \"/home/j\"\"o\" is current".into(),
            "TYPE" => ascii = arg == "A",
            "EPSV" if !o.epsv => say = "500 what?".into(),
            "EPSV" | "PASV" => {
                let l = TcpListener::bind("127.0.0.1:0").await?;
                let port = l.local_addr()?.port();
                data = Some(l);
                // PASV gives a wrong address, which clients must not follow.
                say = match verb {
                    "EPSV" => format!("229 Extended (|||{port}|)"),
                    _ => format!("227 Passive (10,9,8,7,{},{})", port / 256, port % 256),
                };
            }
            "REST" => {
                rest = arg.parse().unwrap();
                say = "350 continue".into();
            }
            "CWD" => cwd = arg,
            "SIZE" => {
                say = match lock(&disk).files.get(&arg) {
                    Some((d, _)) => format!("213 {}", d.len()),
                    None => "550 no such file".into(),
                }
            }
            "MLST" => {
                let d = lock(&disk);
                say = if let Some((f, _)) = d.files.get(&arg) {
                    let size = f.len();
                    format!("250-Here\r\n type=file;size={size};modify=20240228101500; {arg}\r\n250 end")
                } else if d.folders.contains(&arg) {
                    format!("250-Here\r\n type=dir;modify=20240228101500; {arg}\r\n250 end")
                } else {
                    "550 no such file".into()
                }
            }
            "MFMT" => {
                let (stamp, path) = arg.split_once(' ').unwrap();
                lock(&disk).files.get_mut(path).unwrap().1 = compact_time(stamp).unwrap();
                say = "213 ok".into();
            }
            "MKD" => lock(&disk).folders.push(arg),
            "RMD" => lock(&disk).folders.retain(|f| *f != arg),
            "DELE" => {
                if lock(&disk).files.remove(&arg).is_none() {
                    say = "550 no such file".into();
                }
            }
            "RNFR" => {
                say =
                    if lock(&disk).files.contains_key(&arg) { "350 to?" } else { "550 no such file" }.into();
                from = arg;
            }
            "RNTO" => {
                let mut d = lock(&disk);
                let taken = d.no_replace && d.files.contains_key(&arg);
                let refused = match &mut d.refuse_name {
                    Some((name, left)) if *name == arg && *left > 0 => {
                        *left -= 1;
                        true
                    }
                    _ => false,
                };
                if taken || refused {
                    say = "553 not that name".into();
                } else {
                    let f = d.files.remove(&from).unwrap();
                    d.files.insert(arg, f);
                }
            }
            "MLSD" | "LIST" | "RETR" | "STOR" => {
                let offset = std::mem::take(&mut rest);
                let mut body = None;
                if verb == "RETR" {
                    body = lock(&disk).files.get(&arg).map(|f| f.0.clone());
                    match &mut body {
                        None => say = "550 no such file".into(),
                        Some(d) if offset > 0 && offset >= d.len() => say = "554 bad restart".into(),
                        Some(d) => drop(d.drain(..offset)),
                    }
                } else if verb == "STOR" {
                    if lock(&disk).no_hidden && arg.contains("/.") {
                        say = "553 not that name".into();
                    }
                } else {
                    let folder = if verb == "MLSD" { &arg } else { &cwd };
                    body = Some(listing(&lock(&disk), folder, verb, o));
                }
                let l = data.take().unwrap();
                if say != "200 ok" {
                    control.write_all(format!("{say}\r\n").as_bytes()).await?;
                    continue;
                }
                control.write_all(b"150 here it comes\r\n").await?;
                control.flush().await?;
                let mut pipe: BoxStream = Box::new(l.accept().await?.0);
                if protected {
                    pipe = Box::new(acceptor.accept(pipe).await?);
                }
                if let Some(mut body) = body {
                    let rude = verb != "RETR" && {
                        let mut d = lock(&disk);
                        let rude = d.rude > 0;
                        d.rude = d.rude.saturating_sub(1);
                        rude
                    };
                    if rude {
                        let cut = lock(&disk).cut_listing.take();
                        body.truncate(cut.unwrap_or(usize::MAX));
                        pipe.write_all(&body).await?;
                        pipe.flush().await?;
                        drop(pipe);
                        control.write_all(b"226 done\r\n").await?;
                        continue;
                    }
                    let cut = if verb == "RETR" { lock(&disk).cut_after.take() } else { None };
                    body.truncate(cut.unwrap_or(usize::MAX));
                    if ascii {
                        body = String::from_utf8(body).unwrap().replace('\n', "\r\n").into_bytes();
                    }
                    // The client may have hung up on purpose.
                    if pipe.write_all(&body).await.is_err() || pipe.shutdown().await.is_err() {
                        return Ok(());
                    }
                    if cut.is_some() {
                        return Ok(());
                    }
                } else {
                    let mut got = Vec::new();
                    pipe.read_to_end(&mut got).await?;
                    if ascii {
                        got = String::from_utf8(got).unwrap().replace("\r\n", "\n").into_bytes();
                    }
                    let mut d = lock(&disk);
                    let file = d.files.entry(arg).or_default();
                    file.0.truncate(offset);
                    file.0.extend(got);
                }
                say = "226 done".into();
            }
            _ => {}
        }
        control.write_all(format!("{say}\r\n").as_bytes()).await?;
    }
}

fn listing(d: &Disk, folder: &str, verb: &str, o: Options) -> Vec<u8> {
    let base = format!("{}/", folder.trim_end_matches('/'));
    let mut out = String::new();
    if verb == "MLSD" {
        out += "type=cdir;modify=20240101000000; .\r\ntype=pdir;modify=20240101000000; ..\r\n";
    } else if !o.dos {
        out += "total 2\r\ndrwxr-xr-x 2 jo staff 4096 Jan 1 2020 .\r\n";
    }
    let folders = d.folders.iter().map(|f| (f, None));
    for (path, size) in folders.chain(d.files.iter().map(|(p, f)| (p, Some(f.0.len())))) {
        let Some(name) = path.strip_prefix(&base).filter(|n| !n.contains('/')) else { continue };
        let n = size.unwrap_or(0);
        out += &match (verb, o.dos, size.is_none()) {
            ("MLSD", _, true) => format!("type=dir;modify=20240228101500;UNIX.mode=0755; {name}\r\n"),
            ("MLSD", ..) => format!("type=file;size={n};modify=20240228101500;UNIX.mode=0640; {name}\r\n"),
            (_, true, true) => format!("02-28-24  10:15AM       <DIR>          {name}\r\n"),
            (_, true, _) => format!("02-28-24  10:15AM             {n:>8} {name}\r\n"),
            (_, _, true) => format!("drwxr-xr-x   2 jo       staff        4096 Feb 28 10:15 {name}\r\n"),
            _ => format!("-rw-r-----   1 jo       staff    {n:>8} Feb 28 10:15 {name}\r\n"),
        };
    }
    out.into_bytes()
}

async fn read_all(fs: &FtpFs, path: &str) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let more = fs.read(path, out.len() as u64, 10_000).await.unwrap();
        if more.is_empty() {
            return out;
        }
        out.extend(more);
    }
}

fn pattern(len: u32) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn an_ftp_place_is_told_by_its_port_too() {
    let (server, other) = (Server::start(ALL).await, Server::start(ALL).await);
    let first = server.client().await.identity();
    // However the host is written, it is one place.
    let again = server.try_client(true, |c| c.host = "LocalHost".into()).await.unwrap();
    assert_eq!(again.identity(), first);
    // Another server on the same host, with the same login, is another place.
    assert_ne!(other.client().await.identity(), first);
}

#[tokio::test]
async fn files_go_both_ways_in_one_transfer_each() {
    let server = Server::start(ALL).await;
    let big = pattern(100_000);
    server.put("/big file", &big);
    let fs = server.client().await;
    assert_eq!(fs.home().await.unwrap(), "/home/j\"o");
    assert_eq!(read_all(&fs, "/big file").await, big);
    assert_eq!(fs.read("/big file", 99_990, 100).await.unwrap(), &big[99_990..]);
    assert!(fs.read("/big file", 100_000, 10).await.unwrap().is_empty());
    assert!(fs.read("/big file", 100_000, 10).await.unwrap().is_empty(), "asking again at the end");
    fs.write("/up", 0, b"hello ").await.unwrap();
    // Looking around meanwhile does not disturb the upload.
    assert!(fs.list("/").await.is_ok());
    fs.write("/up", 6, b"world").await.unwrap();
    fs.finish("/up").await.unwrap();
    assert_eq!(server.get("/up"), b"hello world");
    fs.write("/up", 11, b"!").await.unwrap();
    fs.finish("/up").await.unwrap();
    assert_eq!(server.get("/up"), b"hello world!");
    fs.write("/empty", 0, b"").await.unwrap();
    fs.finish("/empty").await.unwrap();
    assert_eq!(server.get("/empty"), b"");
    fs.set_modified("/up", 1_700_000_000).await.unwrap();
    assert_eq!(lock(&server.disk).files["/up"].1, 1_700_000_000);
    fs.rename("/up", "/moved").await.unwrap();
    assert_eq!(server.get("/moved"), b"hello world!");
    let count = |verb: &str| server.log().iter().filter(|l| l.starts_with(verb)).count();
    let stored = (count("STOR /.up.shellglow-part"), count("STOR /up"), count("RETR"));
    assert_eq!(stored, (1, 1, 3), "{:?}", server.log());
    assert!(matches!(fs.read("/nope", 0, 10).await, Err(Error::NotFound(_))));
    assert!(matches!(fs.read("/a\r\nDELE /up", 0, 10).await, Err(Error::Invalid(_))));
    assert!(matches!(fs.mkdir("/a\r\nDELE /up").await, Err(Error::Invalid(_))));
}

#[tokio::test]
async fn an_unfinished_upload_never_replaces_the_file() {
    let server = Server::start(ALL).await;
    server.put("/f", b"original");
    let fs = server.client().await;
    fs.write("/f", 0, b"new, but only half").await.unwrap();
    let names = |l: Vec<Entry>| l.into_iter().map(|e| e.name).collect::<Vec<_>>();
    assert_eq!(names(fs.list("/").await.unwrap()), ["f"]);
    // Given up on: what arrived goes, and the file stays as it was.
    fs.remove("/.f.shellglow-part", false).await.unwrap();
    assert_eq!(server.get("/f"), b"original");
    assert_eq!(lock(&server.disk).files.len(), 1);
    fs.write("/f", 0, b"new").await.unwrap();
    fs.finish("/f").await.unwrap();
    assert_eq!(server.get("/f"), b"new");
    assert_eq!(lock(&server.disk).files.len(), 1);
}

#[tokio::test]
async fn replacing_never_leaves_neither_file() {
    let server = Server::start(ALL).await;
    let fs = server.client().await;
    let names = || lock(&server.disk).files.keys().cloned().collect::<Vec<_>>();
    server.put("/f", b"old");
    // The old one steps aside for the new one, and goes once that is there.
    lock(&server.disk).no_replace = true;
    fs.write("/f", 0, b"new").await.unwrap();
    fs.finish("/f").await.unwrap();
    assert_eq!((server.get("/f"), names()), (b"new".to_vec(), vec!["/f".to_string()]));
    // The new one is refused twice, before and after the old one stepped aside: the old one comes back.
    lock(&server.disk).no_replace = false;
    lock(&server.disk).refuse_name = Some(("/f", 2));
    fs.write("/f", 0, b"newer").await.unwrap();
    assert!(fs.finish("/f").await.is_err());
    assert_eq!(server.get("/f"), b"new");
    assert_eq!(server.get("/.f.shellglow-part"), b"newer", "and what was sent is kept");
    assert!(!server.log().contains(&"DELE /f".to_string()), "{:?}", server.log());
    fs.finish("/f").await.unwrap();
    assert_eq!((server.get("/f"), names()), (b"newer".to_vec(), vec!["/f".to_string()]));
    // It can't come back either: the error says where it is.
    lock(&server.disk).refuse_name = Some(("/f", 3));
    fs.write("/f", 0, b"last").await.unwrap();
    let told = fs.finish("/f").await.unwrap_err().to_string();
    assert!(told.contains("/.f.shellglow-part-old"), "{told}");
    assert_eq!(server.get("/.f.shellglow-part-old"), b"newer");
}

#[tokio::test]
async fn an_upload_that_vanished_is_not_called_finished() {
    let server = Server::start(ALL).await;
    let fs = server.client().await;
    server.put("/f", b"old");
    fs.write("/f", 0, b"new").await.unwrap();
    // End the upload, then take it away behind this connection's back.
    let one = server.client().await;
    while !lock(&server.disk).files.contains_key("/.f.shellglow-part") {
        fs.write("/f", 3, b"").await.unwrap();
        if let Some(t) = fs.unpark("/f", true) {
            let conn = fs.end_upload(t).await.unwrap();
            fs.release(conn);
        }
    }
    one.simple("DELE /.f.shellglow-part".into()).await.unwrap();
    assert!(fs.finish("/f").await.is_err());
    assert_eq!(server.get("/f"), b"old");
    // One sent whole before the app started again is put in place without writing more.
    server.put("/.g.shellglow-part", b"whole");
    one.finish("/g").await.unwrap();
    assert_eq!(server.get("/g"), b"whole");
    assert!(one.finish("/nothing").await.is_err());
}

#[tokio::test]
async fn an_upload_into_the_file_itself_is_remembered_until_it_ends() {
    let server = Server::start(ALL).await;
    lock(&server.disk).no_hidden = true;
    let fs = server.try_client(true, |c| c.max_connections = 1).await.unwrap();
    fs.write("/f", 0, b"abc").await.unwrap();
    assert!(fs.writes_in_place("/f").await);
    // The only connection is needed for something else meanwhile.
    fs.list("/").await.unwrap();
    assert!(fs.writes_in_place("/f").await);
    fs.write("/f", 3, b"def").await.unwrap();
    fs.finish("/f").await.unwrap();
    assert!(!fs.writes_in_place("/f").await);
    assert_eq!(server.get("/f"), b"abcdef");
    fs.write("/g", 0, b"abc").await.unwrap();
    fs.discard_unfinished("/g").await.unwrap();
    assert!(!fs.writes_in_place("/g").await, "given up");
}

#[tokio::test]
async fn every_kind_of_listing_is_understood() {
    let old = Options { mlsd: false, epsv: false, ..ALL };
    for options in [ALL, old, Options { dos: true, ..old }] {
        let server = Server::start(options).await;
        lock(&server.disk).folders.extend(["/in/my folder".to_string(), "/in".to_string()]);
        server.put("/in/ça va.txt", b"12345");
        let fs = server.client().await;
        let list = fs.list("/in").await.unwrap();
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!((list[0].name.as_str(), list[0].kind), ("my folder", EntryKind::Folder));
        assert_eq!((list[1].name.as_str(), list[1].size), ("ça va.txt", 5));
        assert_eq!(list[1].modified, Some(1_709_115_300));
        assert_eq!(list[1].mode, if options.dos { None } else { Some(0o640) });
        assert_eq!(fs.stat("/in/ça va.txt").await.unwrap().size, 5);
        assert_eq!(fs.stat("/in").await.unwrap().kind, EntryKind::Folder);
        assert_eq!(fs.stat("/").await.unwrap().kind, EntryKind::Folder);
        assert!(matches!(fs.stat("/in/nope").await, Err(Error::NotFound(_))));
        fs.remove("/in", true).await.unwrap();
        let d = lock(&server.disk);
        assert!(d.files.is_empty() && d.folders.is_empty());
    }
}

#[test]
fn unusual_listing_lines() {
    let now = 1_709_121_600;
    let link = parse_list("lrwxrwxrwx 1 root root 7 Dec 31 23:59 bin -> usr/bin", now).unwrap();
    assert_eq!((link.name.as_str(), link.kind), ("bin", EntryKind::Link));
    assert_eq!(link.modified, unix_time(2023, 12, 31, 23, 59, 0), "a date ahead is from last year");
    let no_group = parse_list("-rwsr-xr-x 1 root 99 Feb 29 2020  two  spaces", now).unwrap();
    assert_eq!((no_group.name.as_str(), no_group.size), (" two  spaces", 99));
    assert_eq!(no_group.mode, Some(0o4755));
    assert_eq!(no_group.modified, unix_time(2020, 2, 29, 0, 0, 0));
    let iso = parse_list("-rw-r--r-- 1 u g 5 2024-02-28 10:15 f", now).unwrap();
    assert_eq!(iso.modified, Some(1_709_115_300));
    let dos = parse_list("12-31-1999  12:05AM  1,234 a b", now).unwrap();
    assert_eq!((dos.name.as_str(), dos.size), ("a b", 1234));
    assert_eq!(dos.modified, unix_time(1999, 12, 31, 0, 5, 0));
    for bad in ["", "total 5", "-rw", "crw-rw---- 1 root tty 4, 1 Feb 28 10:15 tty1"] {
        assert!(parse_list(bad, now).is_none(), "{bad}");
    }
}

#[tokio::test]
async fn tls_protects_commands_and_files_and_is_verified() {
    for security in [FtpSecurity::ExplicitTls, FtpSecurity::ImplicitTls] {
        let server = Server::start(Options { tls: Some(security), ..ALL }).await;
        server.put("/f", b"secret");
        let refused = server.try_client(false, |_| {}).await.err().unwrap();
        assert!(matches!(refused, Error::HostKey(_)), "{refused}");
        assert!(!server.log().iter().any(|l| l.starts_with("PASS")), "no password before trust");
        let fs = server.client().await;
        assert_eq!(read_all(&fs, "/f").await, b"secret");
        fs.write("/g", 0, b"up").await.unwrap();
        fs.finish("/g").await.unwrap();
        assert_eq!(server.get("/g"), b"up");
        assert_eq!(fs.list("/").await.unwrap().len(), 2);
        assert!(server.log().contains(&"PROT P".to_string()));
    }
    // A server without TLS is never used in plain text instead.
    let plain = Server::start(ALL).await;
    let failed = plain.try_client(true, |c| c.security = FtpSecurity::ExplicitTls).await;
    assert!(matches!(failed, Err(Error::Connect(_))));
    assert!(!plain.log().iter().any(|l| l.starts_with("USER")));
}

#[tokio::test]
async fn a_listing_cut_short_over_tls_is_noticed() {
    let server = Server::start(Options { tls: Some(FtpSecurity::ExplicitTls), ..ALL }).await;
    server.put("/a", b"1");
    server.put("/b", b"2");
    let fs = server.client().await;
    // Without TLS's goodbye but whole: read twice, and fine.
    lock(&server.disk).rude = 2;
    assert_eq!(fs.list("/").await.unwrap().len(), 2);
    let mlsd = |s: &Server| s.log().iter().filter(|l| l.starts_with("MLSD")).count();
    assert_eq!(mlsd(&server), 2);
    {
        let mut d = lock(&server.disk);
        (d.rude, d.cut_listing) = (1, Some(100));
    }
    assert!(matches!(fs.list("/").await, Err(Error::Protocol(_))));
}

#[tokio::test]
async fn a_lost_connection_is_reopened_once() {
    let server = Server::start(ALL).await;
    let big = pattern(50_000);
    server.put("/big", &big);
    let fs = server.client().await;
    lock(&server.disk).drop_on = Some("MLSD");
    assert_eq!(fs.list("/").await.unwrap().len(), 1);
    lock(&server.disk).cut_after = Some(20_000);
    assert_eq!(read_all(&fs, "/big").await, big);
    let wrong = server.try_client(true, |c| c.password = Secret::new("no")).await.err().unwrap();
    assert!(matches!(wrong, Error::Auth(_)));
}

#[tokio::test]
async fn text_mode_converts_line_endings() {
    let server = Server::start(ALL).await;
    server.put("/t", b"a\nb\n");
    let fs = server.try_client(true, |c| c.mode = TransferMode::Ascii).await.unwrap();
    let local: &[u8] = if cfg!(windows) { b"a\r\nb\r\n" } else { b"a\nb\n" };
    assert_eq!(read_all(&fs, "/t").await, local);
    fs.write("/u", 0, b"x\r\ny\r").await.unwrap();
    fs.write("/u", 5, b"\nz\n").await.unwrap();
    fs.finish("/u").await.unwrap();
    assert_eq!(server.get("/u"), b"x\ny\nz\n");
    assert!(matches!(fs.read("/t", 2, 10).await, Err(Error::Unsupported(_))));
    // What is refused is not promised.
    let binary = server.client().await.capabilities();
    for cap in [Capability::Resume, Capability::RandomAccess] {
        assert_eq!(fs.capabilities().support(cap), crate::fs::Support::No);
        assert!(binary.has(cap));
    }
}

#[tokio::test]
async fn one_connection_is_enough_for_many_files() {
    let server = Server::start(ALL).await;
    server.put("/a", &[b'a'; 3000]);
    server.put("/b", &[b'b'; 3000]);
    let fs = server.try_client(true, |c| c.max_connections = 1).await.unwrap();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for i in 0..3 {
        a.extend(fs.read("/a", i * 1000, 1000).await.unwrap());
        b.extend(fs.read("/b", i * 1000, 1000).await.unwrap());
        fs.write("/up", i * 3, b"abc").await.unwrap();
    }
    fs.finish("/up").await.unwrap();
    assert_eq!((a, b), (vec![b'a'; 3000], vec![b'b'; 3000]));
    assert_eq!(server.get("/up"), b"abcabcabc");
}
