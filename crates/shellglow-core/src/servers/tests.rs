// SPDX-License-Identifier: GPL-3.0-only
//! Every server, through the public interface, over loopback.

use super::*;
use crate::fs::BoxFuture;
use std::path::Path;
use std::sync::Mutex;
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// A folder for one test. `share` is the server's root; `secret.txt` lies beside it, outside.
pub(super) struct Place(PathBuf);

impl Place {
    pub(super) fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!("shellglow-servers-{:x}", u64::from_le_bytes(random)));
        std::fs::create_dir_all(path.join("share/sub")).unwrap();
        std::fs::write(path.join("secret.txt"), "top secret").unwrap();
        std::fs::write(path.join("share/hello.txt"), "0123456789").unwrap();
        std::fs::write(path.join("share/sub/a & b.html"), "<p>hi</p>").unwrap();
        std::fs::create_dir(path.join("outside")).unwrap();
        std::fs::write(path.join("outside/inner.txt"), "top secret").unwrap();
        link_folder(&path.join("outside"), &path.join("share/escape"));
        Self(path)
    }
    pub(super) fn share(&self) -> PathBuf {
        self.0.join("share")
    }
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.share().join(name)).unwrap()
    }
    /// Where the firewall's openings are written down.
    pub(super) fn ledger(&self) -> PathBuf {
        self.0.join("firewall-openings.txt")
    }
    pub(super) fn config(&self, kind: ServerKind) -> ServerConfig {
        ServerConfig::new(kind, self.share())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn link_folder(to: &Path, link: &Path) {
    std::os::unix::fs::symlink(to, link).unwrap();
}

#[cfg(windows)]
fn link_folder(to: &Path, link: &Path) {
    // A junction needs no special rights, unlike a symbolic link.
    let path = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let args = ["/C", "mklink", "/J", &path(link), &path(to)];
    assert!(std::process::Command::new("cmd").args(args).output().unwrap().status.success());
}

pub(super) async fn run(config: ServerConfig) -> ServerHandle {
    start(config, ServerGuard::loopback_only()).await.unwrap()
}

/// Wait for an event that says `text`.
async fn saw(handle: &mut ServerHandle, text: &str) {
    let wait = async {
        loop {
            let event = format!("{:?}", handle.events.recv().await.unwrap());
            if event.contains(text) {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap_or_else(|_| panic!("no event says {text}"));
}

fn secret(text: &str) -> Option<Secret> {
    Some(Secret::new(text))
}

// ---- starting and stopping ----

#[tokio::test]
async fn guard_refuses_what_is_not_allowed() {
    let place = Place::new();
    let denied = |r: Result<ServerHandle>| matches!(r, Err(Error::Denied(_)));
    let http = || place.config(ServerKind::Http);
    assert!(denied(start(http(), ServerGuard::default()).await), "off by default");
    let mut guard = ServerGuard::loopback_only();
    guard.allowed.remove(&ServerKind::Http);
    assert!(denied(start(http(), guard).await), "kind not allowed");
    for bind in ["0.0.0.0", "192.168.1.1", "::"] {
        let config = ServerConfig { bind: bind.parse().unwrap(), ..http() };
        assert!(denied(start(config, ServerGuard::loopback_only()).await), "{bind}");
    }
}

#[tokio::test]
async fn unusable_settings_are_refused() {
    let place = Place::new();
    let invalid = |r: Result<ServerHandle>| matches!(r, Err(Error::Invalid(_)));
    let guard = ServerGuard::loopback_only;
    assert!(invalid(start(place.config(ServerKind::Ssh), guard()).await), "SSH without password");
    let empty = ServerConfig { password: secret(""), ..place.config(ServerKind::Ssh) };
    assert!(invalid(start(empty, guard()).await), "empty password");
    let telnet = ServerConfig { shell: Some(Arc::new(EchoShell)), ..place.config(ServerKind::Telnet) };
    assert!(invalid(start(telnet, guard()).await), "Telnet without password");
    let telnet = ServerConfig { password: secret("pw"), ..place.config(ServerKind::Telnet) };
    assert!(invalid(start(telnet, guard()).await), "Telnet without shell");
    assert!(invalid(start(place.config(ServerKind::Cron), guard()).await), "Cron without runner");
    let missing = ServerConfig::new(ServerKind::Http, place.0.join("nowhere"));
    assert!(matches!(start(missing, guard()).await, Err(Error::NotFound(_))));
}

#[test]
fn clear_text_servers_warn_beyond_loopback() {
    for kind in ServerKind::ALL {
        let mut config = ServerConfig { password: secret("pw"), ..ServerConfig::new(kind, ".") };
        assert!(config.warnings().is_empty(), "{kind:?} on loopback");
        config.bind = "0.0.0.0".parse().unwrap();
        let warned = config.warnings().iter().any(|w| w.contains("clear text"));
        let expected =
            [ServerKind::Http, ServerKind::Ftp, ServerKind::Tftp, ServerKind::Telnet, ServerKind::Syslog];
        assert_eq!(warned, expected.contains(&kind), "{kind:?}");
    }
    assert!(
        !format!(
            "{:?}",
            ServerConfig { password: secret("hunter2"), ..ServerConfig::new(ServerKind::Ftp, ".") }
        )
        .contains("hunter2")
    );
}

#[tokio::test]
async fn servers_start_stop_and_stop_by_themselves() {
    let place = Place::new();
    let mut handle = run(place.config(ServerKind::Http)).await;
    let addr = handle.addr();
    assert!(addr.ip().is_loopback() && addr.port() != 0);
    saw(&mut handle, "Started").await;
    let mut open = TcpStream::connect(addr).await.unwrap();
    handle.stop().await;
    assert!(!handle.is_running());
    saw(&mut handle, "Stopped").await;
    // Clients are dropped and the port is free again.
    assert!(matches!(open.read(&mut [0]).await, Ok(0) | Err(_)));
    assert!(is_free(addr).await);

    let mut handle = run(ServerConfig { auto_stop_secs: Some(0), ..place.config(ServerKind::Dns) }).await;
    saw(&mut handle, "Stopped").await;
}

// ---- HTTP ----

async fn http(addr: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = Vec::new();
    // The server may reset the connection after refusing an upload.
    let _ = stream.read_to_end(&mut reply).await;
    String::from_utf8_lossy(&reply).into_owned()
}

fn get(path: &str, headers: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{headers}\r\n")
}

#[tokio::test]
async fn http_serves_files_ranges_and_listings() {
    let place = Place::new();
    let mut handle = run(place.config(ServerKind::Http)).await;
    let addr = handle.addr();
    let reply = http(addr, &get("/hello.txt", "")).await;
    assert!(reply.starts_with("HTTP/1.1 200 OK") && reply.ends_with("\r\n\r\n0123456789"), "{reply}");
    assert!(reply.contains("Content-Type: text/plain") && reply.contains("Last-Modified: "));
    saw(&mut handle, "GET /hello.txt 200").await;
    for (range, body) in [("2-4", "234"), ("7-", "789"), ("-2", "89"), ("8-100", "89")] {
        let reply = http(addr, &get("/hello.txt", &format!("Range: bytes={range}\r\n"))).await;
        assert!(reply.starts_with("HTTP/1.1 206") && reply.ends_with(&format!("\r\n\r\n{body}")), "{reply}");
    }
    let reply = http(addr, &get("/hello.txt", "Range: bytes=10-\r\n")).await;
    assert!(reply.starts_with("HTTP/1.1 416") && reply.contains("bytes */10"), "{reply}");

    let reply = http(addr, &get("/sub/", "")).await;
    assert!(reply.contains("href=\"./a%20%26%20b.html\">a &amp; b.html<"), "{reply}");
    let reply = http(addr, &get("/", "")).await;
    assert!(reply.contains("sub/") && !reply.contains("escape"), "links outside stay hidden: {reply}");
    assert!(http(addr, &get("/sub", "")).await.contains("Location: /sub/\r\n"));
    assert!(http(addr, &get("/sub/a%20%26%20b.html", "")).await.contains("text/html"));
    std::fs::write(place.share().join("index.html"), "welcome").unwrap();
    assert!(http(addr, &get("/?x=1", "")).await.ends_with("welcome"));
    let reply = http(addr, &get("/hello.txt", "").replace("GET", "HEAD")).await;
    assert!(reply.contains("Content-Length: 10") && reply.ends_with("\r\n\r\n"), "{reply}");
}

#[tokio::test]
async fn http_keeps_connections_open() {
    let place = Place::new();
    let handle = run(place.config(ServerKind::Http)).await;
    let mut stream = TcpStream::connect(handle.addr()).await.unwrap();
    for _ in 0..2 {
        stream.write_all(b"GET /hello.txt HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut seen = Vec::new();
        while !seen.ends_with(b"0123456789") {
            assert_ne!(stream.read_buf(&mut seen).await.unwrap(), 0);
        }
    }
}

#[tokio::test]
async fn http_refuses_to_leave_the_root() {
    let place = Place::new();
    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Http) }).await;
    for path in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/sub/..%2f..%2fsecret.txt",
        "/..%5csecret.txt",
        "/C:/Windows/win.ini",
        "/C:%5cWindows%5cwin.ini",
        "//localhost/c$/Windows/win.ini",
        "/escape/inner.txt",
        "/hello.txt%00.html",
    ] {
        let reply = http(handle.addr(), &get(path, "")).await;
        assert!(reply.starts_with("HTTP/1.1 403"), "{path}: {reply}");
        let put = get(path, "Content-Length: 0\r\n").replace("GET", "PUT");
        let reply = http(handle.addr(), &put).await;
        assert!(reply.starts_with("HTTP/1.1 403"), "PUT {path}: {reply}");
    }
    let reply = http(handle.addr(), &get("/escape/", "")).await;
    assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");
}

#[tokio::test]
async fn http_refuses_broken_and_foreign_requests() {
    let place = Place::new();
    let handle = run(place.config(ServerKind::Http)).await;
    let big = format!("X: {}\r\n", "a".repeat(20_000));
    for (request, status) in [
        (get("/", &big), "431"),
        ("nonsense\r\n\r\n".into(), "400"),
        (get("/", "Content-Length: 1\r\nContent-Length: 2\r\n"), "400"),
        (get("/", "Transfer-Encoding: chunked\r\n"), "411"),
        (get("/", "").replace("127.0.0.1", "evil.example"), "421"),
        (get("/", "").replace("GET", "DELETE"), "405"),
        (get("/nothing", ""), "404"),
    ] {
        let reply = http(handle.addr(), &request).await;
        assert!(reply.starts_with(&format!("HTTP/1.1 {status}")), "{status}: {reply}");
    }
}

#[tokio::test]
async fn http_uploads_only_when_allowed() {
    let place = Place::new();
    let put =
        "PUT /new.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 4\r\n\r\ndata";
    let handle = run(place.config(ServerKind::Http)).await;
    assert!(http(handle.addr(), put).await.starts_with("HTTP/1.1 403"));
    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Http) }).await;
    assert!(http(handle.addr(), put).await.starts_with("HTTP/1.1 201"));
    assert!(http(handle.addr(), put).await.starts_with("HTTP/1.1 200"));
    assert_eq!(place.read("new.txt"), "data");
    // An upload that breaks off leaves nothing behind.
    let mut stream = TcpStream::connect(handle.addr()).await.unwrap();
    stream.write_all(put.replace("new", "half").replace(": 4", ": 99").as_bytes()).await.unwrap();
    stream.shutdown().await.unwrap();
    let _ = stream.read_to_end(&mut Vec::new()).await;
    // Removed in the background, so the server's threads never wait on the disk.
    let names = || -> Vec<String> {
        std::fs::read_dir(place.share())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    };
    for _ in 0..200 {
        if !names().iter().any(|n| n.contains("half") || n.contains(".part")) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("left behind: {:?}", names());
}

#[tokio::test]
async fn http_asks_for_the_password() {
    use base64::Engine;
    let place = Place::new();
    let config = ServerConfig {
        user: Some("joe".into()),
        password: secret("pa:ss"),
        ..place.config(ServerKind::Http)
    };
    let handle = run(config).await;
    let with = |login: &str| {
        let code = base64::engine::general_purpose::STANDARD.encode(login);
        get("/hello.txt", &format!("Authorization: Basic {code}\r\n"))
    };
    assert!(http(handle.addr(), &get("/hello.txt", "")).await.contains("WWW-Authenticate: Basic"));
    assert!(http(handle.addr(), &with("joe:wrong")).await.starts_with("HTTP/1.1 401"));
    assert!(http(handle.addr(), &with("ann:pa:ss")).await.starts_with("HTTP/1.1 401"));
    assert!(http(handle.addr(), &with("joe:pa:ss")).await.starts_with("HTTP/1.1 200"));
    // A user name alone is asked for too, as FTP does.
    let handle = run(ServerConfig { user: Some("joe".into()), ..place.config(ServerKind::Http) }).await;
    assert!(http(handle.addr(), &get("/hello.txt", "")).await.starts_with("HTTP/1.1 401"));
    assert!(http(handle.addr(), &with("ann:x")).await.starts_with("HTTP/1.1 401"));
    assert!(http(handle.addr(), &with("joe:x")).await.starts_with("HTTP/1.1 200"));
}

#[tokio::test]
async fn http_refuses_a_username_basic_auth_cannot_represent() {
    let place = Place::new();
    let cfg = ServerConfig { user: Some("first:last".into()), ..place.config(ServerKind::Http) };
    assert!(matches!(start(cfg, ServerGuard::loopback_only()).await, Err(Error::Invalid(_))));
}

// ---- TFTP ----

struct Tftp {
    socket: UdpSocket,
    server: SocketAddr,
}

impl Tftp {
    async fn new(server: SocketAddr) -> Self {
        Self { socket: UdpSocket::bind("127.0.0.1:0").await.unwrap(), server }
    }
    async fn ask(&self, opcode: u8, fields: &[&str]) {
        let mut packet = vec![0, opcode];
        for field in fields {
            packet.extend(field.as_bytes());
            packet.push(0);
        }
        self.socket.send_to(&packet, self.server).await.unwrap();
    }
    async fn next(&self) -> (Vec<u8>, SocketAddr) {
        let mut buffer = vec![0; 20_000];
        let wait = tokio::time::timeout(Duration::from_secs(5), self.socket.recv_from(&mut buffer));
        let (n, from) = wait.await.unwrap().unwrap();
        buffer.truncate(n);
        (buffer, from)
    }
    async fn ack(&self, block: &[u8], to: SocketAddr) {
        self.socket.send_to(&[0, 4, block[0], block[1]], to).await.unwrap();
    }
}

#[tokio::test]
async fn tftp_sends_files_with_options_and_again_when_lost() {
    let place = Place::new();
    let body: Vec<u8> = (0..2500u32).map(|n| n as u8).collect();
    std::fs::write(place.share().join("image.bin"), &body).unwrap();
    let mut handle = run(place.config(ServerKind::Tftp)).await;
    let client = Tftp::new(handle.addr()).await;
    client.ask(1, &["image.bin", "octet", "blksize", "1000", "tsize", "0", "odd", "1"]).await;
    let (reply, from) = client.next().await;
    assert_eq!(reply, b"\0\x06blksize\x001000\0tsize\x002500\0");
    assert_ne!(from, handle.addr(), "a transfer has its own port");
    client.ack(&[0, 0], from).await;
    let mut received: Vec<u8> = Vec::new();
    loop {
        let (data, _) = client.next().await;
        assert_eq!(data[1], 3);
        if received.is_empty() {
            // Say nothing the first time: the block has to come again.
            assert_eq!(client.next().await.0, data);
        }
        received.extend(&data[4..]);
        client.ack(&data[2..4], from).await;
        if data.len() < 1004 {
            break;
        }
    }
    assert_eq!(received, body);
    saw(&mut handle, "get image.bin").await;
}

#[tokio::test]
async fn tftp_gives_up_soon_on_clients_that_never_answer() {
    let place = Place::new();
    let mut handle = run(place.config(ServerKind::Tftp)).await;
    let client = Tftp::new(handle.addr()).await;
    let started = std::time::Instant::now();
    // Someone asks in another's name, for the longest wait there is; the other never answers.
    client.ask(1, &["hello.txt", "octet", "timeout", "10"]).await;
    let wait = async {
        loop {
            if format!("{:?}", handle.events.recv().await.unwrap()).contains("stopped answering") {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(9), wait).await.expect("still sending after 9 seconds");
    assert!(started.elapsed() < Duration::from_secs(8), "{:?}", started.elapsed());
    // It was sent twice at most.
    let mut sent = 0;
    let mut buffer = [0u8; 600];
    while let Ok(Ok(_)) =
        tokio::time::timeout(Duration::from_millis(100), client.socket.recv(&mut buffer)).await
    {
        sent += 1;
    }
    assert!((1..=2).contains(&sent), "{sent}");
}

#[tokio::test]
async fn tftp_translates_netascii() {
    let place = Place::new();
    std::fs::write(place.share().join("text"), "a\nb\rc").unwrap();
    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Tftp) }).await;
    let client = Tftp::new(handle.addr()).await;
    client.ask(1, &["text", "NetASCII"]).await;
    let (data, from) = client.next().await;
    assert_eq!(&data[4..], b"a\r\nb\r\0c");
    client.ack(&data[2..4], from).await;
    client.ask(2, &["back", "netascii"]).await;
    let (_, from) = client.next().await;
    client.socket.send_to(&data, from).await.unwrap();
    assert_eq!(client.next().await.0, [0, 4, 0, 1]);
    assert_eq!(place.read("back"), "a\nb\rc");
}

#[tokio::test]
async fn tftp_receives_files_only_when_allowed_and_inside_the_root() {
    let place = Place::new();
    let handle = run(place.config(ServerKind::Tftp)).await;
    let client = Tftp::new(handle.addr()).await;
    client.ask(2, &["up.bin", "octet"]).await;
    assert_eq!(client.next().await.0[..4], [0, 5, 0, 2], "read-only");
    for path in ["../secret.txt", "..\\secret.txt", "C:\\Windows\\win.ini", "escape/inner.txt", "//x/y"] {
        client.ask(1, &[path, "octet"]).await;
        assert_eq!(client.next().await.0[..4], [0, 5, 0, 2], "{path}");
    }
    client.ask(1, &["missing", "octet"]).await;
    assert_eq!(client.next().await.0[..4], [0, 5, 0, 1]);

    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Tftp) }).await;
    let client = Tftp::new(handle.addr()).await;
    client.ask(2, &["up.bin", "octet"]).await;
    let (reply, from) = client.next().await;
    assert_eq!(reply, [0, 4, 0, 0]);
    let full = [[0u8, 3, 0, 1].as_slice(), &[7; 512]].concat();
    client.socket.send_to(&full, from).await.unwrap();
    assert_eq!(client.next().await.0, [0, 4, 0, 1]);
    client.socket.send_to(&[0, 3, 0, 2, 9], from).await.unwrap();
    assert_eq!(client.next().await.0, [0, 4, 0, 2]);
    // A repeated last block is answered again.
    client.socket.send_to(&[0, 3, 0, 2, 9], from).await.unwrap();
    assert_eq!(client.next().await.0, [0, 4, 0, 2]);
    assert_eq!(std::fs::read(place.share().join("up.bin")).unwrap().len(), 513);
}

// ---- FTP ----

struct Ftp(BufReader<TcpStream>);

impl Ftp {
    async fn connect(addr: SocketAddr) -> Self {
        let mut ftp = Self(BufReader::new(TcpStream::connect(addr).await.unwrap()));
        assert!(ftp.reply().await.starts_with("220"));
        ftp
    }
    async fn signed_in(addr: SocketAddr) -> Self {
        let mut ftp = Self::connect(addr).await;
        ftp.say("USER anonymous").await;
        assert!(ftp.say("PASS x").await.starts_with("230"));
        ftp
    }
    async fn reply(&mut self) -> String {
        let mut text = String::new();
        loop {
            let start = text.len();
            let read = self.0.read_line(&mut text);
            tokio::time::timeout(Duration::from_secs(5), read).await.unwrap().unwrap();
            let line = &text[start..];
            let last =
                line.len() > 3 && line.as_bytes()[..3].iter().all(u8::is_ascii_digit) && &line[3..4] == " ";
            if last || line.is_empty() {
                return text;
            }
        }
    }
    async fn say(&mut self, command: &str) -> String {
        self.0.get_mut().write_all(format!("{command}\r\n").as_bytes()).await.unwrap();
        self.reply().await
    }
    async fn data(&mut self) -> TcpStream {
        let reply = self.say("EPSV").await;
        let port = reply.split('|').nth(3).unwrap().parse().unwrap();
        TcpStream::connect(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port)).await.unwrap()
    }
    async fn fetch(&mut self, command: &str) -> String {
        let mut data = self.data().await;
        assert!(self.say(command).await.starts_with("150"), "{command}");
        let mut text = String::new();
        data.read_to_string(&mut text).await.unwrap();
        assert!(self.reply().await.starts_with("226"));
        text
    }
    async fn store(&mut self, command: &str, body: &str) {
        let mut data = self.data().await;
        assert!(self.say(command).await.starts_with("150"), "{command}");
        data.write_all(body.as_bytes()).await.unwrap();
        drop(data);
        assert!(self.reply().await.starts_with("226"));
    }
}

#[tokio::test]
async fn ftp_lists_and_fetches() {
    let place = Place::new();
    let handle = run(place.config(ServerKind::Ftp)).await;
    let mut ftp = Ftp::signed_in(handle.addr()).await;
    assert!(ftp.say("FEAT").await.contains("REST STREAM"));
    assert!(ftp.say("OPTS UTF8 ON").await.starts_with("200"));
    assert!(ftp.say("TYPE I").await.starts_with("200"));
    assert!(ftp.say("PWD").await.starts_with("257 \"/\""));
    let list = ftp.fetch("LIST -la").await;
    assert!(
        list.contains("drwxr-xr-x") && list.contains(" hello.txt\r\n") && !list.contains("escape"),
        "{list}"
    );
    assert_eq!(ftp.fetch("NLST sub").await, "a & b.html\r\n");
    assert!(ftp.fetch("MLSD").await.contains("type=file;size=10;modify="));
    assert_eq!(ftp.fetch("RETR hello.txt").await, "0123456789");
    ftp.say("REST 6").await;
    assert_eq!(ftp.fetch("RETR hello.txt").await, "6789");
    assert_eq!(ftp.fetch("RETR hello.txt").await, "0123456789", "REST counts once");
    assert_eq!(ftp.say("SIZE hello.txt").await, "213 10\r\n");
    assert_eq!(ftp.say("MDTM hello.txt").await.trim().len(), "213 20260101000000".len());
    assert!(ftp.say("CWD sub").await.starts_with("250"));
    assert!(ftp.say("PWD").await.contains("\"/sub\""));
    assert!(ftp.say("CDUP").await.starts_with("250"));
    for change in ["DELE hello.txt", "MKD new", "RNFR hello.txt", "STOR new.txt", "APPE hello.txt"] {
        assert!(ftp.say(change).await.starts_with("550"), "{change} is read-only");
    }
    assert!(ftp.say("PASV").await.starts_with("227 Entering Passive Mode (127,0,0,1,"));
    assert!(ftp.say("QUIT").await.starts_with("221"));
}

#[tokio::test]
async fn ftp_changes_files_when_allowed() {
    let place = Place::new();
    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Ftp) }).await;
    let mut ftp = Ftp::signed_in(handle.addr()).await;
    ftp.store("STOR up.txt", "hello world").await;
    ftp.store("APPE up.txt", "!").await;
    ftp.say("REST 6").await;
    ftp.store("STOR up.txt", "there").await;
    assert_eq!(place.read("up.txt"), "hello there");
    assert!(ftp.say("MKD box").await.starts_with("257 \"/box\""));
    assert!(ftp.say("RNFR up.txt").await.starts_with("350"));
    assert!(ftp.say("RNTO box/moved.txt").await.starts_with("250"));
    assert_eq!(place.read("box/moved.txt"), "hello there");
    assert!(ftp.say("RNTO x").await.starts_with("503"));
    assert!(ftp.say("DELE box/moved.txt").await.starts_with("250"));
    assert!(ftp.say("RMD box").await.starts_with("250"));
    assert!(!place.share().join("box").exists());
}

#[tokio::test]
async fn ftp_refuses_to_leave_the_root() {
    let place = Place::new();
    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Ftp) }).await;
    let mut ftp = Ftp::signed_in(handle.addr()).await;
    for path in [
        "../secret.txt",
        "/../secret.txt",
        "sub/../../secret.txt",
        "..\\secret.txt",
        "C:/x",
        "escape/inner.txt",
    ] {
        for verb in ["RETR", "SIZE", "DELE", "RNFR", "MKD", "STOR", "CWD"] {
            let reply = ftp.say(&format!("{verb} {path}")).await;
            assert!(reply.starts_with("550"), "{verb} {path}: {reply}");
        }
    }
    assert!(ftp.say("CWD ..").await.starts_with("550"));
    assert!(ftp.say("RMD /").await.starts_with("550"));
    assert!(ftp.say("PORT 10,0,0,9,200,10").await.starts_with("504"), "only to the client itself");
    assert!(ftp.say("PORT 127,0,0,1,0,22").await.starts_with("504"), "no low ports");
    assert!(ftp.say("EPRT |1|10.0.0.9|5000|").await.starts_with("504"));
    assert_eq!(std::fs::read_to_string(place.0.join("secret.txt")).unwrap(), "top secret");
}

#[tokio::test]
async fn ftp_connects_back_to_the_client() {
    let place = Place::new();
    let handle = run(place.config(ServerKind::Ftp)).await;
    let mut ftp = Ftp::signed_in(handle.addr()).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let [high, low] = listener.local_addr().unwrap().port().to_be_bytes();
    assert!(ftp.say(&format!("PORT 127,0,0,1,{high},{low}")).await.starts_with("200"));
    assert!(ftp.say("RETR hello.txt").await.starts_with("150"));
    let mut text = String::new();
    listener.accept().await.unwrap().0.read_to_string(&mut text).await.unwrap();
    assert_eq!(text, "0123456789");
}

#[tokio::test]
async fn ftp_asks_for_the_password() {
    let place = Place::new();
    let config =
        ServerConfig { user: Some("joe".into()), password: secret("pw"), ..place.config(ServerKind::Ftp) };
    let handle = run(config).await;
    let mut ftp = Ftp::connect(handle.addr()).await;
    assert!(ftp.say("LIST").await.starts_with("530"));
    for (user, password, code) in [("joe", "no", "530"), ("ann", "pw", "530"), ("joe", "pw", "230")] {
        assert!(ftp.say(&format!("USER {user}")).await.starts_with("331"));
        assert!(ftp.say(&format!("PASS {password}")).await.starts_with(code), "{user}");
    }
}

// ---- SSH and SFTP ----

struct Checked(Option<String>);

impl russh::client::Handler for Checked {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> std::result::Result<bool, russh::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = key else { return Ok(false) };
        Ok(self.0.as_deref() == Some(&key.fingerprint(russh::keys::HashAlg::Sha256).to_string()))
    }
}

async fn ssh(handle: &ServerHandle, password: &str) -> Option<russh::client::Handle<Checked>> {
    let checked = Checked(handle.host_key_fingerprint().map(String::from));
    let config = Arc::new(russh::client::Config::default());
    let mut session = russh::client::connect(config, handle.addr(), checked).await.unwrap();
    session.authenticate_password("joe", password).await.unwrap().success().then_some(session)
}

async fn sftp(session: &russh::client::Handle<Checked>) -> russh_sftp::client::SftpSession {
    let channel = session.channel_open_session().await.unwrap();
    channel.request_subsystem(true, "sftp").await.unwrap();
    russh_sftp::client::SftpSession::new(channel.into_stream()).await.unwrap()
}

fn ssh_config(place: &Place) -> ServerConfig {
    ServerConfig { user: Some("joe".into()), password: secret("pw"), ..place.config(ServerKind::Ssh) }
}

#[tokio::test]
async fn ssh_checks_the_password() {
    let place = Place::new();
    let mut handle = run(ssh_config(&place)).await;
    assert!(ssh(&handle, "wrong").await.is_none());
    saw(&mut handle, "wrong user name or password").await;
    assert!(ssh(&handle, "pw").await.is_some());
    saw(&mut handle, "signed in as joe").await;
}

#[tokio::test]
async fn sftp_reads_and_changes_files() {
    let place = Place::new();
    let handle = run(ServerConfig { read_only: false, ..ssh_config(&place) }).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let files = sftp(&session).await;
    assert_eq!(files.canonicalize(".").await.unwrap(), "/");
    assert_eq!(files.canonicalize("/sub/..").await.unwrap(), "/");
    let mut names: Vec<_> = files.read_dir("/").await.unwrap().map(|e| e.file_name()).collect();
    names.sort();
    assert_eq!(names, ["hello.txt", "sub"], "links outside stay hidden");
    assert_eq!(files.read("/hello.txt").await.unwrap(), b"0123456789");
    let meta = files.metadata("/hello.txt").await.unwrap();
    assert!(meta.is_regular() && meta.size == Some(10));

    let body: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
    files.write("/up.bin", &body).await.unwrap();
    assert_eq!(files.read("/up.bin").await.unwrap(), body);
    let mut times = russh_sftp::protocol::FileAttributes::empty();
    times.mtime = Some(1_000_000_000);
    times.atime = Some(1_000_000_000);
    files.set_metadata("/up.bin", times).await.unwrap();
    assert_eq!(files.metadata("/up.bin").await.unwrap().mtime, Some(1_000_000_000));
    files.create_dir("/box").await.unwrap();
    files.rename("/up.bin", "/box/up.bin").await.unwrap();
    assert!(files.rename("/box/up.bin", "/hello.txt").await.is_err(), "renaming never replaces");
    files.remove_file("/box/up.bin").await.unwrap();
    files.remove_dir("/box").await.unwrap();
    assert!(!files.try_exists("/box").await.unwrap());
    handle.stop().await;
    assert!(files.read("/hello.txt").await.is_err(), "stopping ends open sessions");
}

#[tokio::test]
async fn sftp_holds_one_connection_to_its_share_of_open_files() {
    let place = Place::new();
    for n in 0..150 {
        std::fs::write(place.share().join(format!("f{n:03}")), "x").unwrap();
    }
    let handle = run(ssh_config(&place)).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let (one, two) = (sftp(&session).await, sftp(&session).await);
    let mut kept = Vec::new();
    for _ in 0..200 {
        kept.push(one.open("/hello.txt").await.unwrap());
    }
    // Another session on the same connection shares what is left.
    let mut more = 0;
    while two.open("/hello.txt").await.is_ok_and(|f| {
        kept.push(f);
        true
    }) {
        more += 1;
        assert!(more <= 56, "more than its share");
    }
    assert_eq!(more, 56);
    // Closing gives places back.
    let file = kept.pop().unwrap();
    drop(file);
    let mut back = false;
    for _ in 0..50 {
        if let Ok(f) = two.open("/hello.txt").await {
            kept.push(f);
            back = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(back, "a closed file gives its place back");
    drop(kept);

    // A big folder is listed whole, a page at a time.
    let session = ssh(&handle, "pw").await.unwrap();
    let files = sftp(&session).await;
    assert_eq!(files.read_dir("/").await.unwrap().count(), 152);
}

/// A client may ask for far more than it has been sent: the answers then wait for it to make room, and that
/// news arrives behind its other requests. A server that stopped reading meanwhile would wait forever.
#[tokio::test]
async fn sftp_answers_a_client_that_asks_far_ahead() {
    use russh_sftp::protocol::{FileAttributes, OpenFlags};
    const PIECE: usize = 32 * 1024;
    let place = Place::new();
    std::fs::write(place.share().join("big"), vec![7; PIECE]).unwrap();
    let handle = run(ssh_config(&place)).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let channel = session.channel_open_session().await.unwrap();
    channel.request_subsystem(true, "sftp").await.unwrap();
    let files = Arc::new(russh_sftp::client::RawSftpSession::new(channel.into_stream()));
    files.init().await.unwrap();
    let file = files.open("/big", OpenFlags::READ, FileAttributes::empty()).await.unwrap().handle;
    let mut asked = tokio::task::JoinSet::new();
    for _ in 0..1000 {
        let (files, file) = (files.clone(), file.clone());
        asked.spawn(async move { files.read(file, 0, PIECE as u32).await.map(|d| d.data.len()) });
    }
    while let Some(answer) = asked.join_next().await {
        assert_eq!(answer.unwrap().unwrap(), PIECE);
    }
}

#[tokio::test]
async fn sftp_refuses_to_leave_the_root() {
    let place = Place::new();
    let handle = run(ServerConfig { read_only: false, ..ssh_config(&place) }).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let files = sftp(&session).await;
    for path in [
        "/../secret.txt",
        "../secret.txt",
        "/sub/../../secret.txt",
        "..\\secret.txt",
        "C:/Windows/win.ini",
        "/escape/inner.txt",
    ] {
        assert!(files.read(path).await.is_err(), "read {path}");
        assert!(files.write(path, b"x").await.is_err(), "write {path}");
        assert!(files.metadata(path).await.is_err(), "stat {path}");
        assert!(files.remove_file(path).await.is_err(), "remove {path}");
        assert!(files.rename("/hello.txt", path).await.is_err(), "rename to {path}");
        assert!(files.create_dir(path).await.is_err(), "mkdir {path}");
    }
    assert!(files.read_dir("/escape").await.is_err());
    assert!(files.symlink("/link", "/etc").await.is_err());
    assert_eq!(std::fs::read_to_string(place.0.join("secret.txt")).unwrap(), "top secret");
}

#[tokio::test]
async fn sftp_read_only_changes_nothing() {
    let place = Place::new();
    let handle = run(ssh_config(&place)).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let files = sftp(&session).await;
    assert!(files.write("/hello.txt", b"x").await.is_err());
    assert!(files.remove_file("/hello.txt").await.is_err());
    assert!(files.create_dir("/new").await.is_err());
    assert!(files.rename("/hello.txt", "/x").await.is_err());
    assert!(files.set_metadata("/hello.txt", russh_sftp::protocol::FileAttributes::empty()).await.is_err());
    assert_eq!(place.read("hello.txt"), "0123456789");
}

/// Everything a channel prints until it closes, and its exit status.
async fn collect(channel: &mut russh::Channel<russh::client::Msg>) -> (String, Option<u32>) {
    let (mut text, mut status) = (Vec::new(), None);
    let read = async {
        while let Some(message) = channel.wait().await {
            match message {
                russh::ChannelMsg::Data { data } => {
                    text.extend_from_slice(&data);
                    // Windows' terminal asks where the cursor is before it prints anything.
                    if data.windows(4).any(|w| w == b"\x1b[6n") {
                        channel.data_bytes(&b"\x1b[1;1R"[..]).await.unwrap();
                    }
                }
                russh::ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                _ => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(8), read).await.unwrap();
    (String::from_utf8_lossy(&text).into_owned(), status)
}

#[tokio::test]
async fn ssh_shells_are_off_unless_injected() {
    let place = Place::new();
    let handle = run(ssh_config(&place)).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let mut channel = session.channel_open_session().await.unwrap();
    channel.exec(true, "echo hi").await.unwrap();
    assert!(matches!(channel.wait().await, Some(russh::ChannelMsg::Failure)));
    assert!(
        session.channel_open_direct_tcpip("127.0.0.1", 80, "127.0.0.1", 1).await.is_err(),
        "no forwarding"
    );
}

#[tokio::test]
async fn ssh_runs_commands_and_shells() {
    let place = Place::new();
    let handle =
        run(ServerConfig { shell: Some(Arc::new(PlatformShell::default())), ..ssh_config(&place) }).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let mut channel = session.channel_open_session().await.unwrap();
    channel.exec(true, "echo \"hello there\"&& exit 3").await.unwrap();
    let (text, status) = collect(&mut channel).await;
    assert!(text.contains("hello there"), "{text}");
    assert_eq!(status, Some(3));
    let mut channel = session.channel_open_session().await.unwrap();
    channel.request_pty(false, "xterm", 90, 30, 0, 0, &[]).await.unwrap();
    channel.exec(true, "echo in-a-terminal").await.unwrap();
    let (text, status) = collect(&mut channel).await;
    assert!(text.contains("in-a-terminal"), "{text}");
    assert_eq!(status, Some(0));

    let handle = run(ServerConfig { shell: Some(Arc::new(EchoShell)), ..ssh_config(&place) }).await;
    let session = ssh(&handle, "pw").await.unwrap();
    let mut channel = session.channel_open_session().await.unwrap();
    channel.request_shell(true).await.unwrap();
    channel.data_bytes(&b"typed"[..]).await.unwrap();
    channel.eof().await.unwrap();
    assert_eq!(collect(&mut channel).await, ("typed".into(), Some(0)));
}

// ---- Telnet ----

async fn until(stream: &mut TcpStream, text: &str) -> Vec<u8> {
    let mut seen = Vec::new();
    let read = async {
        while !String::from_utf8_lossy(&seen).contains(text) {
            assert_ne!(stream.read_buf(&mut seen).await.unwrap(), 0, "closed before {text}");
        }
    };
    tokio::time::timeout(Duration::from_secs(5), read).await.unwrap_or_else(|_| panic!("never saw {text}"));
    seen
}

#[tokio::test]
async fn telnet_signs_in_and_passes_bytes() {
    let place = Place::new();
    let config = ServerConfig {
        user: Some("joe".into()),
        password: secret("pw"),
        shell: Some(Arc::new(EchoShell)),
        ..place.config(ServerKind::Telnet)
    };
    let mut handle = run(config).await;
    let mut stream = TcpStream::connect(handle.addr()).await.unwrap();
    let hello = until(&mut stream, "login: ").await;
    assert!(hello.starts_with(&[255, 251, 1, 255, 251, 3, 255, 253, 31]), "{hello:?}");
    stream.write_all(b"joe\r\0").await.unwrap();
    until(&mut stream, "Password: ").await;
    stream.write_all(b"nope\r\n").await.unwrap();
    let seen = until(&mut stream, "login: ").await;
    assert!(!String::from_utf8_lossy(&seen).contains("nope"), "passwords aren't echoed");
    // An unknown option is turned down; the window size is taken out of the data.
    stream.write_all(b"\xff\xfd\x18\xff\xfa\x1f\0\x50\0\x18\xff\xf0joe\r\n").await.unwrap();
    let seen = until(&mut stream, "Password: ").await;
    assert!(seen.windows(3).any(|w| w == [255, 252, 24]), "{seen:?}");
    stream.write_all(b"pw\r\n").await.unwrap();
    saw(&mut handle, "signed in as joe").await;
    stream.write_all(b"over\xff\xff here").await.unwrap();
    let seen = until(&mut stream, "here").await;
    assert!(seen.ends_with(b"over\xff\xff here"), "{seen:?}");
    stream.write_all(&[4]).await.unwrap();
    assert_eq!(stream.read(&mut [0]).await.unwrap(), 0);
}

// ---- Cron ----

#[test]
fn cron_schedules_find_the_next_time() {
    let from = datetime!(2026-12-03 10:07:30 +1); // a Thursday
    for (schedule, expected) in [
        ("* * * * *", datetime!(2026-12-03 10:08 +1)),
        ("*/15 * * * *", datetime!(2026-12-03 10:15 +1)),
        ("0 9-17/4 * * *", datetime!(2026-12-03 13:00 +1)),
        ("7 10 * * *", datetime!(2026-12-04 10:07 +1)),
        ("30 6 1 * *", datetime!(2027-01-01 6:30 +1)),
        ("0 0 * * mon,SAT", datetime!(2026-12-05 0:00 +1)),
        ("0 0 * * 7", datetime!(2026-12-06 0:00 +1)),
        ("0 0 * * 5-7", datetime!(2026-12-04 0:00 +1)),
        ("0 0 13 * fri", datetime!(2026-12-04 0:00 +1)), // either day
        ("0 0 */2 * fri", datetime!(2026-12-11 0:00 +1)), // both: an odd day that is a Friday
        ("0 0 29 feb *", datetime!(2028-02-29 0:00 +1)),
        ("50/5 23 31 12 *", datetime!(2026-12-31 23:50 +1)),
        ("@hourly", datetime!(2026-12-03 11:00 +1)),
        ("@daily", datetime!(2026-12-04 0:00 +1)),
        ("@weekly", datetime!(2026-12-06 0:00 +1)),
        ("@monthly", datetime!(2027-01-01 0:00 +1)),
        ("@yearly", datetime!(2027-01-01 0:00 +1)),
    ] {
        assert_eq!(Schedule::parse(schedule).unwrap().next_after(from), Some(expected), "{schedule}");
    }
    assert_eq!(Schedule::parse("0 0 30 2 *").unwrap().next_after(from), None);
    assert_eq!(Schedule::parse("@reboot").unwrap().next_after(from), None);
    for bad in [
        "",
        "* * * *",
        "60 * * * *",
        "* 24 * * *",
        "* * 0 * *",
        "5-1 * * * *",
        "*/0 * * * *",
        "* * * foo *",
        "@never",
        "+5 * * * *",
    ] {
        assert!(Schedule::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn crontabs_are_read_line_by_line() {
    let jobs = parse_crontab("# backup\n\n*/5 *  * * *\techo a  b\n@daily tidy up\n").unwrap();
    let commands: Vec<_> = jobs.iter().map(|j| j.command.as_str()).collect();
    assert_eq!(commands, ["echo a  b", "tidy up"]);
    for (bad, line) in [("* * * * *", "line 1"), ("\nPATH=/bin", "line 2"), ("@daily", "line 1")] {
        assert!(parse_crontab(bad).unwrap_err().to_string().contains(line), "{bad:?}");
    }
}

/// Jumps ahead whenever someone waits, until the end.
struct FastClock {
    now: Mutex<OffsetDateTime>,
    end: OffsetDateTime,
}

impl Clock for FastClock {
    fn now(&self) -> OffsetDateTime {
        *self.now.lock().unwrap()
    }
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let mut now = self.now.lock().unwrap();
        if *now + duration > self.end {
            return Box::pin(std::future::pending());
        }
        *now += duration;
        // A moment for the jobs to finish.
        Box::pin(tokio::time::sleep(Duration::from_millis(2)))
    }
}

/// A clock that moves to summer time (one hour on) at `switch`.
struct SummerClock {
    inner: Arc<FastClock>,
    switch: OffsetDateTime,
}

impl Clock for SummerClock {
    fn now(&self) -> OffsetDateTime {
        let now = self.inner.now();
        let offset = if now >= self.switch { time::macros::offset!(+1) } else { time::UtcOffset::UTC };
        now.to_offset(offset)
    }
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.inner.sleep(duration)
    }
}

struct Recorder {
    clock: Arc<dyn Clock>,
    ran: Mutex<Vec<String>>,
}

impl CommandRunner for Recorder {
    fn run(&self, command: &str, _folder: &Path) -> BoxFuture<'static, Result<CommandOutcome>> {
        let now = self.clock.now();
        self.ran.lock().unwrap().push(format!("{:02}:{:02} {command}", now.hour(), now.minute()));
        let code = Some(i32::from(command == "fail"));
        let output = if command == "fail" { "it went\r\n  wrong\u{1b}[31m\u{202e}" } else { "" }.to_string();
        Box::pin(async move { Ok(CommandOutcome { code, output }) })
    }
}

#[tokio::test]
async fn cron_keeps_local_time_when_the_clock_changes_to_summer_time() {
    let place = Place::new();
    // Few minutes in all: each is a real wait, and Windows' timers are coarse.
    let fast = Arc::new(FastClock {
        now: Mutex::new(datetime!(2026-03-29 00:50 UTC)),
        end: datetime!(2026-03-29 01:45 UTC),
    });
    let clock: Arc<dyn Clock> =
        Arc::new(SummerClock { inner: fast, switch: datetime!(2026-03-29 00:55 UTC) });
    let runner = Arc::new(Recorder { clock: clock.clone(), ran: Mutex::default() });
    let config = ServerConfig {
        // Half past two on the wall is half past one in UTC; read in the old offset it would be an hour late.
        crontab: "30 2 * * * morning\n".into(),
        runner: Some(runner.clone()),
        clock,
        ..place.config(ServerKind::Cron)
    };
    let mut handle = run(config).await;
    saw(&mut handle, "ran morning").await;
    handle.stop().await;
    assert_eq!(*runner.ran.lock().unwrap(), ["02:30 morning"], "nine o'clock as the clock on the wall says");
}

#[tokio::test]
async fn cron_platform_runner_does_not_wait_for_what_a_command_left_running() {
    // The background program keeps the output open long after the command itself has ended.
    let command =
        if cfg!(windows) { "start /b ping -n 30 127.0.0.1 >nul & echo done" } else { "sleep 30 & echo done" };
    let started = std::time::Instant::now();
    let outcome = PlatformRunner::default().run(command, &std::env::temp_dir()).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    assert_eq!(outcome.code, Some(0));
    assert!(outcome.output.contains("done"), "{}", outcome.output);
}

#[tokio::test]
async fn cron_runs_jobs_when_they_are_due() {
    let place = Place::new();
    let clock = Arc::new(FastClock {
        now: Mutex::new(datetime!(2026-12-03 10:58:10 UTC)),
        end: datetime!(2026-12-03 11:31 UTC),
    });
    let runner = Arc::new(Recorder { clock: clock.clone(), ran: Mutex::default() });
    let config = ServerConfig {
        crontab: "@reboot begin\n*/15 * * * * quarter\n@hourly hour\n20 11 * * * fail\n".into(),
        runner: Some(runner.clone()),
        clock,
        ..place.config(ServerKind::Cron)
    };
    let mut handle = run(config).await;
    assert_eq!(handle.addr().port(), 0);
    // What it printed, on one line, without anything that would disturb the log.
    saw(&mut handle, "fail failed with code 1: it went wrong[31m").await;
    saw(&mut handle, "ran quarter").await;
    handle.stop().await;
    let ran = runner.ran.lock().unwrap().clone();
    assert_eq!(
        ran,
        ["10:58 begin", "11:00 quarter", "11:00 hour", "11:15 quarter", "11:20 fail", "11:30 quarter"]
    );
}

#[tokio::test]
async fn cron_platform_runner_runs_commands() {
    let place = Place::new();
    let outcome = PlatformRunner::default().run("echo \"it works\"&& exit 4", &place.share()).await.unwrap();
    assert_eq!(outcome.code, Some(4));
    assert!(outcome.output.contains("it works"), "{}", outcome.output);
}

// ---- DNS ----

async fn dns(server: SocketAddr, name: &str, kind: u16) -> Vec<u8> {
    let mut packet = vec![0xAB, 0xCD, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.split('.') {
        packet.push(u8::try_from(label.len()).unwrap());
        packet.extend(label.as_bytes());
    }
    packet.push(0);
    packet.extend(kind.to_be_bytes());
    packet.extend([0, 1]);
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    socket.send_to(b"junk", server).await.unwrap(); // ignored
    socket.send_to(&packet, server).await.unwrap();
    let mut reply = vec![0; 600];
    let n = tokio::time::timeout(Duration::from_secs(5), socket.recv(&mut reply)).await.unwrap().unwrap();
    reply.truncate(n);
    assert_eq!(reply[..2], [0xAB, 0xCD]);
    assert_eq!(reply[2] & 0x84, 0x84, "an authoritative reply");
    reply
}

#[tokio::test]
async fn dns_answers_only_for_its_hosts() {
    let place = Place::new();
    let config = ServerConfig {
        hosts: vec![
            ("Router.Lan.".into(), "10.0.0.1".parse().unwrap()),
            ("router.lan".into(), "10.0.0.2".parse().unwrap()),
            ("six.lan".into(), "fd00::1".parse().unwrap()),
        ],
        ..place.config(ServerKind::Dns)
    };
    let mut handle = run(config).await;
    let addr = handle.addr();
    let reply = dns(addr, "ROUTER.lan", 1).await;
    assert_eq!((reply[3] & 15, reply[7]), (0, 2));
    assert!(reply.ends_with(&[0, 4, 10, 0, 0, 2]));
    saw(&mut handle, "router.lan: 2 answers").await;
    let reply = dns(addr, "six.lan", 28).await;
    assert_eq!(reply[reply.len() - 16..], "fd00::1".parse::<std::net::Ipv6Addr>().unwrap().octets());
    let reply = dns(addr, "six.lan", 1).await;
    assert_eq!((reply[3] & 15, reply[7]), (0, 0), "known, but has no such address");
    let reply = dns(addr, "1.0.0.10.in-addr.arpa", 12).await;
    assert!(reply.ends_with(b"\x06router\x03lan\0"));
    let six = format!("1.{}0.0.d.f.ip6.arpa", "0.".repeat(27));
    assert!(dns(addr, &six, 12).await.ends_with(b"\x03six\x03lan\0"));
    let reply = dns(addr, "example.com", 1).await;
    assert_eq!((reply[3] & 15, reply[7]), (3, 0), "NXDOMAIN");
    assert_eq!(reply[3] & 0x80, 0, "never asks elsewhere");
}

#[tokio::test]
async fn dns_answers_one_address_only_so_often() {
    let place = Place::new();
    let config = ServerConfig {
        hosts: vec![("nas.lan".into(), "10.0.0.5".parse().unwrap())],
        ..place.config(ServerKind::Dns)
    };
    let handle = run(config).await;
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut q = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 3];
    q.extend(b"nas\x03lan\x00\x00\x01\x00\x01");
    for _ in 0..200 {
        socket.send_to(&q, handle.addr()).await.unwrap();
    }
    let mut answered = 0;
    let mut buffer = [0u8; 512];
    while tokio::time::timeout(Duration::from_millis(500), socket.recv(&mut buffer)).await.is_ok() {
        answered += 1;
    }
    assert!((1..=80).contains(&answered), "{answered} of 200 answered");
}

// ---- NTP ----

/// The stratum in the server's reply to a version 4 client question.
async fn ntp_stratum(server: SocketAddr) -> u8 {
    let mut q = [0u8; 48];
    q[0] = (4 << 3) | 3;
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    socket.send_to(&q, server).await.unwrap();
    let mut reply = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(5), socket.recv(&mut reply)).await.unwrap().unwrap();
    assert_eq!((n, reply[0] & 7), (48, 4), "a server's reply");
    reply[1]
}

#[tokio::test]
async fn ntp_replies_with_the_chosen_stratum() {
    let place = Place::new();
    let usual = run(place.config(ServerKind::Ntp)).await;
    assert_eq!(ntp_stratum(usual.addr()).await, NTP_STRATUM, "the usual one when none is picked");
    for stratum in [1, 3, 15] {
        let handle = run(ServerConfig { stratum, ..place.config(ServerKind::Ntp) }).await;
        assert_eq!(ntp_stratum(handle.addr()).await, stratum);
    }
}

#[tokio::test]
async fn ntp_refuses_a_stratum_it_cannot_give() {
    let place = Place::new();
    for stratum in [0, 16, 255] {
        let config = ServerConfig { stratum, ..place.config(ServerKind::Ntp) };
        let r = start(config, ServerGuard::loopback_only()).await;
        assert!(matches!(r, Err(Error::Invalid(_))), "stratum {stratum}");
    }
}

// ---- speed test ----

#[tokio::test]
async fn speed_test_measures_throughput() {
    let place = Place::new();
    let mut handle = run(place.config(ServerKind::Iperf)).await;
    let measured = measure_throughput(handle.addr(), Duration::from_millis(200)).await.unwrap();
    assert!(measured.bytes > 0 && measured.mbit_per_s() > 1.0, "{measured:?}");
    saw(&mut handle, "Mbit/s").await;
    let mut other = TcpStream::connect(handle.addr()).await.unwrap();
    other.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    saw(&mut handle, "not a speed test client").await;
}

#[tokio::test]
async fn every_server_remembers_its_clients() {
    let place = Place::new();
    let mut config = place.config(ServerKind::Dns);
    config.hosts = vec![("nas.home".into(), "10.0.0.5".parse().unwrap())];
    let handle = run(config).await;
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    // A question for nas.home, type A.
    let mut q = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 3];
    q.extend(b"nas\x04home\x00\x00\x01\x00\x01");
    socket.send_to(&q, handle.addr()).await.unwrap();
    let mut buffer = [0u8; 512];
    tokio::time::timeout(std::time::Duration::from_secs(5), socket.recv_from(&mut buffer))
        .await
        .unwrap()
        .unwrap();
    let peers = handle.peers();
    assert_eq!(peers.len(), 1);
    assert_eq!((peers[0].address.as_str(), peers[0].state), ("127.0.0.1", super::PeerState::Answered));
}

// ---- sharing a folder, clients' shares, rates and ports ----

#[tokio::test]
async fn commands_never_run_where_others_can_leave_files() {
    let place = Place::new();
    let runner: Arc<dyn CommandRunner> = Arc::new(PlatformRunner::default());
    let cron = || ServerConfig {
        crontab: "@daily tidy".into(),
        runner: Some(runner.clone()),
        ..place.config(ServerKind::Cron)
    };
    let writable = || ServerConfig { read_only: false, ..place.config(ServerKind::Http) };

    // Cron first, then a server that lets others change its files: refused, in either order.
    let first = run(cron()).await;
    let refused = start(writable(), ServerGuard::loopback_only()).await.err().unwrap();
    assert!(matches!(refused, Error::Denied(_)), "{refused}");
    assert!(refused.to_string().contains("read-only"), "{refused}");
    // A server that only shares its files is fine.
    let reader = run(place.config(ServerKind::Http)).await;
    first.stop().await;
    drop(first);
    reader.stop().await;

    let writer = run(writable()).await;
    let refused = start(cron(), ServerGuard::loopback_only()).await.err().unwrap();
    assert!(refused.to_string().contains("Cron runs commands"), "{refused}");
    // A folder inside the shared one is shared too.
    let inner = ServerConfig { root: place.share().join("sub"), ..cron() };
    assert!(start(inner, ServerGuard::loopback_only()).await.is_err());
    writer.stop().await;
    drop(writer);
    // Once the writer has stopped, its folder is free.
    let again = run(cron()).await;
    again.stop().await;
}

#[test]
fn one_address_gets_only_its_share_of_clients() {
    let shares = Shares::default();
    let far: IpAddr = "203.0.113.9".parse().unwrap();
    let mut held: Vec<Slot> = (0..PER_ADDRESS).map(|_| shares.admit(far).unwrap()).collect();
    assert!(shares.admit(far).is_none());
    // Another address of the same IPv6 network counts as the same.
    let six: IpAddr = "2001:db8:1:2::1".parse().unwrap();
    let neighbour: IpAddr = "2001:db8:1:2::ffff".parse().unwrap();
    for _ in 0..PER_ADDRESS {
        held.push(shares.admit(six).unwrap());
    }
    assert!(shares.admit(neighbour).is_none());
    drop(held.swap_remove(0));
    held.push(shares.admit(far).unwrap());
    assert!(shares.admit(far).is_none());
    // This computer is never held to a share.
    for _ in 0..PER_ADDRESS * 2 {
        held.push(shares.admit(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap());
    }
}

#[test]
fn one_address_may_only_ask_so_often() {
    let rate = Rate::new(10, 3);
    let (a, b): (IpAddr, IpAddr) = ("192.0.2.1".parse().unwrap(), "192.0.2.2".parse().unwrap());
    let now = Instant::now();
    assert!((0..3).all(|_| rate.allow(a, now)));
    assert!(!rate.allow(a, now), "the burst is used up");
    assert!(rate.allow(b, now), "others still may");
    assert!(!rate.allow(a, now + Duration::from_millis(50)));
    assert!(rate.allow(a, now + Duration::from_millis(150)), "one more after a tenth of a second");
    assert!(!rate.allow(a, now + Duration::from_millis(150)));
}

#[test]
fn a_full_table_is_swept_at_most_once_per_refill() {
    // Refilled in 300 ms: an address not heard from for that long is forgotten, but only by a sweep.
    let rate = Rate::new(10, 3);
    let now = Instant::now();
    let ms = |n: u64| now + Duration::from_millis(n);
    let ip = |n: usize| IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + u32::try_from(n).unwrap()));
    for n in 0..Rate::MOST - 1 {
        assert!(rate.allow(ip(n), now));
    }
    assert!(rate.allow(ip(Rate::MOST), ms(200)));
    // Full, and nothing is old enough yet: swept for nothing, and refused.
    assert!(!rate.allow(ip(Rate::MOST + 1), ms(250)));
    // Most are old enough now, but the last sweep was too recent: refused without one.
    assert!(!rate.allow(ip(Rate::MOST + 1), ms(310)));
    assert_eq!(rate.seen.lock().unwrap().left.len(), Rate::MOST, "not swept again");
    // A refill later it is swept, and the newcomer let in.
    assert!(!rate.allow(ip(Rate::MOST + 1), ms(549)));
    assert!(rate.allow(ip(Rate::MOST + 1), ms(550)));
    assert_eq!(rate.seen.lock().unwrap().left.len(), 1);
}

#[test]
fn ports_that_cannot_be_listened_on_are_explained() {
    let at: SocketAddr = "0.0.0.0:67".parse().unwrap();
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let text = cannot_listen(at, &denied, true).to_string();
    if cfg!(windows) {
        assert!(!text.contains("setcap") && !text.contains("choose another"), "{text}");
    } else if cfg!(target_os = "macos") {
        assert!(text.contains("below 1024 such as 67") && !text.contains("setcap"), "{text}");
        assert!(!text.contains("above 1023"), "a fixed port can't be changed: {text}");
        let text = cannot_listen("0.0.0.0:80".parse().unwrap(), &denied, false).to_string();
        assert!(text.contains("above 1023"), "{text}");
    } else {
        assert!(text.contains("sudo setcap cap_net_bind_service=+ep"), "{text}");
        assert!(text.contains("net.ipv4.ip_unprivileged_port_start=67"), "{text}");
        assert!(!text.contains("above 1023"), "a fixed port can't be changed: {text}");
        let text = cannot_listen("0.0.0.0:80".parse().unwrap(), &denied, false).to_string();
        assert!(text.contains("above 1023"), "{text}");
    }
    let used = std::io::Error::from(std::io::ErrorKind::AddrInUse);
    assert!(cannot_listen(at, &used, false).to_string().contains("already in use"));
}

#[tokio::test]
async fn tftp_answers_a_repeated_last_block_only_a_few_times() {
    let place = Place::new();
    let handle = run(ServerConfig { read_only: false, ..place.config(ServerKind::Tftp) }).await;
    let client = Tftp::new(handle.addr()).await;
    client.ask(2, &["again.bin", "octet"]).await;
    let (reply, from) = client.next().await;
    assert_eq!(reply, [0, 4, 0, 0]);
    client.socket.send_to(&[0, 3, 0, 1, 9], from).await.unwrap();
    assert_eq!(client.next().await.0, [0, 4, 0, 1]);
    // A client that never takes the answer as given repeats its last block for ever.
    for _ in 0..30 {
        client.socket.send_to(&[0, 3, 0, 1, 9], from).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut answered = 0;
    let mut buffer = [0u8; 64];
    while let Ok(Ok(_)) =
        tokio::time::timeout(Duration::from_millis(300), client.socket.recv(&mut buffer)).await
    {
        answered += 1;
    }
    assert!(answered <= 4, "answered {answered} times");
}

#[tokio::test]
async fn telnet_drops_a_client_that_sends_only_noise_at_sign_in() {
    let place = Place::new();
    let config = ServerConfig {
        password: secret("pw"),
        shell: Some(Arc::new(EchoShell)),
        ..place.config(ServerKind::Telnet)
    };
    let handle = run(config).await;
    let mut stream = TcpStream::connect(handle.addr()).await.unwrap();
    until(&mut stream, "login: ").await;
    let noise = vec![1u8; 256 * 1024];
    // Writing may fail once the server has had enough.
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.write_all(&noise)).await;
    let closed = async {
        let mut buffer = [0u8; 4096];
        loop {
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), closed).await.expect("the noise was taken for ever");
}

#[tokio::test]
async fn syslog_hears_one_device_only_so_often() {
    let place = Place::new();
    let handle = run(place.config(ServerKind::Syslog)).await;
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    for n in 0..1000 {
        socket.send_to(format!("<14>line {n}").as_bytes(), handle.addr()).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let peers = handle.peers();
    assert_eq!(peers.len(), 1);
    assert!((1..=300).contains(&peers[0].times), "{} of 1000 heard", peers[0].times);
}

#[tokio::test]
async fn a_dns_question_is_counted_once() {
    let place = Place::new();
    let config = ServerConfig {
        hosts: vec![("nas.lan".into(), "10.0.0.5".parse().unwrap())],
        ..place.config(ServerKind::Dns)
    };
    let mut handle = run(config).await;
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut q = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 3];
    q.extend(b"nas\x03lan\x00\x00\x01\x00\x01");
    socket.send_to(&q, handle.addr()).await.unwrap();
    let mut buffer = [0u8; 512];
    tokio::time::timeout(Duration::from_secs(5), socket.recv(&mut buffer)).await.unwrap().unwrap();
    saw(&mut handle, "nas.lan: 1 answers").await;
    let peers = handle.peers();
    assert_eq!(peers.len(), 1);
    assert_eq!((peers[0].times, peers[0].state), (1, PeerState::Answered));
}

#[test]
fn what_clients_say_is_shown_as_it_is() {
    let said = clean("put \u{202e}txt.exe\u{200b} \u{1b}[2J\u{feff}done");
    assert_eq!(said, "put txt.exe ?[2Jdone");
    assert_eq!(clean(&"x".repeat(1000)).chars().count(), 300);
}

#[tokio::test]
async fn a_client_that_fails_badly_still_gives_back_its_place() {
    let shares = Shares::default();
    let far: IpAddr = "203.0.113.9".parse().unwrap();
    let mut held = Vec::new();
    for _ in 0..PER_ADDRESS - 1 {
        held.push(shares.admit(far).unwrap());
    }
    let last = shares.admit(far).unwrap();
    assert!(shares.admit(far).is_none());
    // A client task that panics drops what it held all the same.
    let task = tokio::spawn(async move {
        let _place = last;
        panic!("a client went wrong");
    });
    assert!(task.await.is_err());
    assert!(shares.admit(far).is_some());
}

/// Says whether a port could be listened on anew each time the firewall is asked to change: only when nothing
/// listens there any more.
struct PortWatch {
    at: SocketAddr,
    free: Mutex<Vec<bool>>,
}

impl firewall::Runner for PortWatch {
    fn run(&self, _: std::process::Command, _: Option<&str>) -> std::io::Result<firewall::Ran> {
        self.free.lock().unwrap().push(is_free_now_or_soon(self.at));
        Ok(firewall::Ran { code: Some(0), out: String::new(), err: String::new() })
    }
    fn read(&self, _: &Path) -> std::io::Result<String> {
        Err(std::io::ErrorKind::NotFound.into())
    }
    fn exists(&self, _: &Path) -> bool {
        false
    }
}

/// A keeper for Windows' ways whose firewall is `runner`.
pub(super) fn windows_keeper(runner: Arc<dyn firewall::Runner>, place: &Place) -> Arc<firewall::Keeper> {
    Arc::new(firewall::Keeper::new(
        runner,
        firewall::Os::Windows,
        PathBuf::from(r"C:\Apps\shellglow.exe"),
        place.ledger(),
    ))
}

/// What a start for other computers leaves: the firewall asked for `port`, and the lease given.
pub(super) async fn leased(keeper: &Arc<firewall::Keeper>, kind: ServerKind, port: u16) -> firewall::Lease {
    let (k, epoch) = (keeper.clone(), keeper.epoch());
    let opened = tokio::task::spawn_blocking(move || k.open(kind, port, epoch)).await.unwrap().unwrap();
    assert_eq!(opened.reach, firewall::Reach::Opened);
    opened.lease
}

#[tokio::test(flavor = "multi_thread")]
async fn letting_no_one_connect_stops_the_servers_before_the_firewall_closes() {
    let place = Place::new();
    let mut server = run(place.config(ServerKind::Http)).await;
    let at = server.addr();
    let watch = Arc::new(PortWatch { at, free: Mutex::default() });
    let keeper = windows_keeper(watch.clone(), &place);
    server.lease = Some(leased(&keeper, ServerKind::Http, at.port()).await);
    // The server listened while its rule was made.
    assert_eq!(*watch.free.lock().unwrap(), [false]);
    assert_eq!(stop_then_close(vec![Arc::new(server)], keeper.clone()).await, Ok(()));
    // By the time the rules (the Public networks' one among them) were taken away, nothing listened.
    assert_eq!(*watch.free.lock().unwrap(), [false, true]);
    assert!(!keeper.holds(ServerKind::Http));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_started_again_before_the_firewall_closes_keeps_its_way_in() {
    let place = Place::new();
    let mut server = run(place.config(ServerKind::Http)).await;
    let at = server.addr();
    let watch = Arc::new(PortWatch { at, free: Mutex::default() });
    let keeper = windows_keeper(watch.clone(), &place);
    server.lease = Some(leased(&keeper, ServerKind::Http, at.port()).await);
    let tftp = leased(&keeper, ServerKind::Tftp, 69).await;
    // Other computers may no longer connect: asked for now, done later (the servers stop first, and a change
    // waits its turn).
    let closing = stop_then_close(vec![Arc::new(server)], keeper.clone());
    assert!(!keeper.honours(tftp));
    // They are let connect again before that, and the HTTP server starts again on its port: the rule is there
    // still, so nothing is asked, and the new start has a lease of its own on it.
    let again = leased(&keeper, ServerKind::Http, at.port()).await;
    assert_eq!(watch.free.lock().unwrap().len(), 2);
    assert_eq!(closing.await, Ok(()));
    // The old lease went and the new one stands: nothing was closed, and the Public networks' rule stays.
    assert!(keeper.honours(again) && keeper.is_open(ServerKind::Http));
    assert_eq!(watch.free.lock().unwrap().len(), 2);
    // The TFTP server wasn't among those stopped together: it gives its own lease back once it has stopped.
    let k = keeper.clone();
    assert_eq!(tokio::task::spawn_blocking(move || k.release(&[tftp])).await.unwrap(), Ok(()));
    assert!(keeper.is_open(ServerKind::Http) && !keeper.holds(ServerKind::Tftp));
    assert_eq!(watch.free.lock().unwrap().len(), 3);
    // When the new server stops in its turn, everything goes.
    let k = keeper.clone();
    assert_eq!(tokio::task::spawn_blocking(move || k.release(&[again])).await.unwrap(), Ok(()));
    assert!(!keeper.holds(ServerKind::Http));
    assert_eq!(watch.free.lock().unwrap().len(), 4);
}

/// Counts the firewall's changes, and does something once while the first one waits for its answer.
#[derive(Default)]
pub(super) struct Changes {
    count: std::sync::atomic::AtomicUsize,
    pub(super) meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Changes {
    pub(super) fn count(&self) -> usize {
        self.count.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl firewall::Runner for Changes {
    fn run(&self, command: std::process::Command, _: Option<&str>) -> std::io::Result<firewall::Ran> {
        // firewalld, asked whether it runs: no change yet.
        if command.get_args().any(|a| a == "--state") {
            return Ok(firewall::Ran { code: Some(0), out: "running\n".into(), err: String::new() });
        }
        self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(meanwhile) = self.meanwhile.lock().unwrap().take() {
            meanwhile();
        }
        Ok(firewall::Ran { code: Some(0), out: String::new(), err: String::new() })
    }
    fn read(&self, _: &Path) -> std::io::Result<String> {
        Err(std::io::ErrorKind::NotFound.into())
    }
    fn exists(&self, path: &Path) -> bool {
        path.ends_with("firewall-cmd")
    }
}

/// A port that is free now and that no other test is given meanwhile: below those the system hands out by itself.
pub(super) fn port_of_its_own() -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(21_000);
    loop {
        let port = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert!(port < 30_000, "no port is free");
        if can_be_had(port) {
            return port;
        }
    }
}

/// Whether nothing has `port`, asked without listening there. A program that another test starts just then holds a
/// copy of every open socket until it runs (between fork and exec).
///
/// - On Linux: asks with a socket bound to `0.0.0.0:port` with `SO_REUSEADDR` and never listening; a leftover copy
///   that never listened keeps no server from the port, whereas one that listened would.
/// - On macOS: `SO_REUSEADDR` alone does not let a second socket bind the same address and port, listening or not,
///   so a leftover copy of a bound socket turns the server away; instead, asks by trying to connect to
///   `127.0.0.1:port` and takes `ConnectionRefused` as free, leaving no socket bound to `port`.
/// - On Windows: binds `0.0.0.0:port` without `SO_REUSEADDR`, since `SO_REUSEADDR` there would let the port be
///   taken from a running server, and a refused loopback connect takes seconds.
fn can_be_had(port: u16) -> bool {
    ask_for(port).is_some()
}

/// What `port` was asked with, if nothing has it.
#[cfg(not(target_os = "macos"))]
fn ask_for(port: u16) -> Option<impl Sized> {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    // On Windows this would let the port be taken from a server that has it.
    #[cfg(unix)]
    socket.set_reuseaddr(true).unwrap();
    socket.bind((Ipv4Addr::UNSPECIFIED, port).into()).ok()?;
    Some(socket)
}

/// What `port` was asked with, if nothing has it: on macOS, a loopback connect probe so no socket is bound to
/// `port`.
#[cfg(target_os = "macos")]
fn ask_for(port: u16) -> Option<impl Sized> {
    match std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)) {
        Err(err) if err.kind() == std::io::ErrorKind::ConnectionRefused => Some(()),
        _ => None,
    }
}

/// Held here for as long as the server starts, as a program that another test starts may hold its copy. Not on
/// Windows, where no program gets a copy, and listening for other computers makes Windows ask about the test.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn what_a_port_was_asked_with_keeps_no_server_from_it() {
    let place = Place::new();
    let port = port_of_its_own();
    let _copy = ask_for(port).expect("the port was free a moment ago");
    let mut config = place.config(ServerKind::Http);
    // On every address, as in the tests that need such a port.
    (config.bind, config.port) = (IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
    match start(config, for_others()).await {
        Ok(server) => {
            assert!(!can_be_had(port), "a port a server listens on is taken");
            server.stop().await;
        }
        Err(refused) => panic!("{refused}"),
    }
}

/// Everyone may connect, whatever happened meanwhile.
pub(super) fn for_others() -> ServerGuard {
    ServerGuard { allow_non_loopback: true, ..ServerGuard::loopback_only() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_that_can_t_listen_leaves_the_running_server_its_way_in() {
    let place = Place::new();
    let changes = Arc::new(Changes::default());
    let keeper = windows_keeper(changes.clone(), &place);
    // HTTP runs on one port, for other computers.
    let running = leased(&keeper, ServerKind::Http, 8080).await;
    // A second HTTP start gets its rule, and then can't listen: this computer has no such address.
    let mut config = place.config(ServerKind::Http);
    (config.bind, config.port) = ("192.0.2.1".parse().unwrap(), 8081);
    let started = start_for_others(config, for_others, keeper.clone()).await;
    assert!(matches!(started, Err(NotStarted::Server(_))));
    // Its own rule was made and taken away again; the running server's is still there, and its lease stands.
    assert_eq!(changes.count(), 3);
    assert!(keeper.honours(running) && keeper.is_open(ServerKind::Http));
    let k = keeper.clone();
    assert_eq!(tokio::task::spawn_blocking(move || k.release(&[running])).await.unwrap(), Ok(()));
    assert_eq!(changes.count(), 4);
}

/// Whether nothing listens there. A program that another test starts just then holds a copy of every open socket
/// until it runs (between fork and exec), so a port that was given up may stay taken for a moment.
pub(super) async fn is_free(at: SocketAddr) -> bool {
    tokio::task::spawn_blocking(move || is_free_now_or_soon(at)).await.unwrap()
}

/// [`is_free`] for what isn't async.
fn is_free_now_or_soon(at: SocketAddr) -> bool {
    (0..200).any(|_| {
        std::net::TcpListener::bind(at).is_ok() || {
            std::thread::sleep(Duration::from_millis(10));
            false
        }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_from_before_others_were_turned_away_is_turned_away_when_they_may_connect_again() {
    // The rule first (Windows) and the server first (elsewhere). On Windows only the first is tried: the other
    // listens for other computers for a moment, which makes Windows ask about the test itself.
    let orders: &[firewall::Os] =
        if cfg!(windows) { &[firewall::Os::Windows] } else { &[firewall::Os::Windows, firewall::Os::Linux] };
    for os in orders {
        let place = Place::new();
        let changes = Arc::new(Changes::default());
        let keeper = Arc::new(firewall::Keeper::new(
            changes.clone(),
            *os,
            PathBuf::from(r"C:\Apps\shellglow.exe"),
            place.ledger(),
        ));
        // While the firewall's question waits, "Let other computers connect" goes off and on again: the setting
        // says yes at every step of the start.
        let k = keeper.clone();
        *changes.meanwhile.lock().unwrap() = Some(Box::new(move || k.turn_away()));
        let port = port_of_its_own();
        let everywhere = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
        let mut config = place.config(ServerKind::Http);
        (config.bind, config.port) = (everywhere, port);
        let started = start_for_others(config, for_others, keeper.clone()).await;
        let refused = started.err();
        assert!(matches!(refused, Some(NotStarted::Server(Error::Denied(_)))), "{os:?}: {refused:?}");
        // Nothing listens there, and no server counts as reachable.
        assert!(is_free((everywhere, port).into()).await, "{os:?}");
        assert!(!keeper.holds(ServerKind::Http), "{os:?}");
        // The close that the turning away brings takes what was made for it: one change each way.
        assert_eq!(stop_then_close(Vec::new(), keeper.clone()).await, Ok(()));
        assert_eq!(changes.count(), 2, "{os:?}");
        assert!(!place.ledger().exists(), "{os:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_others_away_closes_nothing_under_a_server_that_isn_t_listed_yet() {
    let place = Place::new();
    let changes = Arc::new(Changes::default());
    let keeper = windows_keeper(changes.clone(), &place);
    // A start has finished, and its server listens; whoever asked for it hasn't put it in a list yet.
    let unlisted = leased(&keeper, ServerKind::Http, 8080).await;
    // Off, with no server listed: nothing is stopped, and nothing closes under the one that listens.
    assert_eq!(stop_then_close(Vec::new(), keeper.clone()).await, Ok(()));
    assert_eq!(changes.count(), 1);
    assert!(keeper.holds(ServerKind::Http));
    // Its lease is no longer honoured: whoever has it stops the server, and only then gives it back.
    assert!(!keeper.honours(unlisted));
    let k = keeper.clone();
    assert_eq!(tokio::task::spawn_blocking(move || k.release(&[unlisted])).await.unwrap(), Ok(()));
    assert_eq!(changes.count(), 2);
    assert!(!keeper.holds(ServerKind::Http));
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_closes_every_way_in_and_starts_nothing_more() {
    let place = Place::new();
    let changes = Arc::new(Changes::default());
    let keeper = windows_keeper(changes.clone(), &place);
    // Asked for before quitting; it gets to run only afterwards.
    let mut config = place.config(ServerKind::Http);
    (config.bind, config.port) = (IpAddr::V4(Ipv4Addr::UNSPECIFIED), 8081);
    let late = start_for_others(config, for_others, keeper.clone());
    // A start whose server no list holds has its rule already.
    let _unlisted = leased(&keeper, ServerKind::Tftp, 69).await;
    assert_eq!(stop_then_close_all(Vec::new(), keeper.clone()).await, Ok(()));
    // That rule went too, with one question.
    assert_eq!(changes.count(), 2);
    assert!(!keeper.holds(ServerKind::Tftp));
    assert!(!place.ledger().exists());
    // The late start asks the firewall nothing, and never listens.
    assert!(matches!(late.await, Err(NotStarted::Server(Error::Denied(_)))));
    assert_eq!(changes.count(), 2);
}

/// A firewall whose question is answered only after "Let other computers connect" was turned off.
struct AnsweredLate {
    allowed: Arc<std::sync::atomic::AtomicBool>,
    changes: std::sync::atomic::AtomicUsize,
}

impl firewall::Runner for AnsweredLate {
    fn run(&self, command: std::process::Command, _: Option<&str>) -> std::io::Result<firewall::Ran> {
        use std::sync::atomic::Ordering;
        // firewalld, asked whether it runs: no change yet.
        if command.get_args().any(|a| a == "--state") {
            return Ok(firewall::Ran { code: Some(0), out: "running\n".into(), err: String::new() });
        }
        self.allowed.store(false, Ordering::SeqCst);
        self.changes.fetch_add(1, Ordering::SeqCst);
        Ok(firewall::Ran { code: Some(0), out: String::new(), err: String::new() })
    }
    fn read(&self, _: &Path) -> std::io::Result<String> {
        Err(std::io::ErrorKind::NotFound.into())
    }
    fn exists(&self, path: &Path) -> bool {
        path.ends_with("firewall-cmd")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_under_way_when_others_may_no_longer_connect_never_listens_for_them() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    // The rule first (Windows) and the server first (elsewhere). On Windows only the first is tried: the other
    // listens for other computers for a moment, which makes Windows ask about the test itself.
    let orders: &[firewall::Os] =
        if cfg!(windows) { &[firewall::Os::Windows] } else { &[firewall::Os::Windows, firewall::Os::Linux] };
    for os in orders {
        let place = Place::new();
        let allowed = Arc::new(AtomicBool::new(true));
        let runner = Arc::new(AnsweredLate { allowed: allowed.clone(), changes: AtomicUsize::new(0) });
        let keeper = Arc::new(firewall::Keeper::new(
            runner.clone(),
            *os,
            PathBuf::from(r"C:\Apps\shellglow.exe"),
            place.ledger(),
        ));
        assert!(keeper.system().is_managed(), "{os:?}");
        // A port that is free now.
        let port = port_of_its_own();
        let everywhere = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
        let mut config = place.config(ServerKind::Http);
        (config.bind, config.port) = (everywhere, port);
        let guard = move || ServerGuard {
            allow_non_loopback: allowed.load(Ordering::SeqCst),
            ..ServerGuard::loopback_only()
        };
        // No server was listed when the switch went off, so nothing was there to stop and nothing to close.
        let started = start_for_others(config, guard, keeper.clone()).await;
        let refused = started.err();
        assert!(matches!(refused, Some(NotStarted::Server(Error::Denied(_)))), "{os:?}: {refused:?}");
        // Nothing listens there, and what was opened for it is closed again: one change each way.
        assert!(is_free((everywhere, port).into()).await, "{os:?}");
        assert!(!keeper.holds(ServerKind::Http), "{os:?}");
        assert_eq!(runner.changes.load(Ordering::SeqCst), 2, "{os:?}");
    }
}
