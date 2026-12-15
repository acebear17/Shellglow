// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::transfer::net::direct_dial;
use crate::transfer::testing::test_tls;
use crate::transfer::web::decode;
use std::collections::{BTreeMap, BTreeSet};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[test]
fn digest_matches_the_example_of_rfc_7616() {
    let c = Challenge {
        algorithm: Algorithm::Sha256,
        realm: "http-auth@example.org".into(),
        nonce: "7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v".into(),
        opaque: Some("FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS".into()),
        qop: true,
        count: 1,
    };
    let sign = |c: &Challenge| {
        digest(
            c,
            "Mufasa",
            &Secret::new("Circle of Life"),
            "GET",
            "/dir/index.html",
            "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
        )
    };
    let said = sign(&c);
    assert!(
        said.contains(r#"response="753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1""#),
        "{said}"
    );
    assert!(said.contains("algorithm=SHA-256") && said.contains("nc=00000001"), "{said}");
    assert!(said.contains(r#"opaque="FQhe/"#), "{said}");
    // RFC 7616's MD5 example has a wrong answer (erratum 4897), so MD5 is checked against RFC 2617's.
    let c = Challenge {
        algorithm: Algorithm::Md5,
        realm: "testrealm@host.com".into(),
        nonce: "dcd98b7102dd2f0e8b11d0f600bfb0c093".into(),
        opaque: None,
        qop: true,
        count: 1,
    };
    let said = digest(&c, "Mufasa", &Secret::new("Circle Of Life"), "GET", "/dir/index.html", "0a4f113b");
    assert!(said.contains(r#"response="6629fae49393a05397450978507c4ef1""#), "{said}");
    assert!(said.contains("algorithm=MD5"), "{said}");
}

#[test]
fn ways_of_signing_in_are_read_from_what_the_server_says() {
    let o = offer(r#"Digest realm="a, b", qop="auth,auth-int", algorithm=SHA-256, nonce="n\"1""#);
    let Offer::Digest(c) = o else { panic!("{o:?}") };
    assert_eq!((c.realm.as_str(), c.nonce.as_str(), c.qop, c.opaque), ("a, b", "n\"1", true, None));
    assert_eq!(offer(r#"Basic realm="x""#), Offer::Basic);
    let Offer::Digest(c) = offer(r#"Digest realm="x", nonce="y""#) else { panic!() };
    assert_eq!((c.algorithm, c.qop), (Algorithm::Md5, false));
    assert_eq!(offer(r#"Digest realm="x", algorithm=MD5-sess"#), Offer::OtherDigest("MD5-sess".into()));
    assert_eq!(offer("Negotiate"), Offer::Other("Negotiate".into()));
}

#[test]
fn addresses_and_names_from_the_server() {
    let (e, base) = split_url("https://cloud.example.com/remote.php/dav/files/me%20too/").unwrap();
    assert_eq!(
        (e.host.as_str(), e.port, base.as_str()),
        ("cloud.example.com", 443, "/remote.php/dav/files/me too")
    );
    assert_eq!(split_url("http://nas:5005").unwrap().1, "");
    assert!(split_url("https://h/a?b").is_err());
    assert!(is_plain("http://nas:5005/x") && !is_plain("https://nas/x") && !is_plain("nas/x"));
    let fs =
        WebDavFs::new(WebDavConfig::new("https://h/dav/me too", "u", None), direct_dial(), test_tls(false))
            .unwrap();
    assert_eq!(fs.target("/a b/c+d", false).unwrap(), "/dav/me%20too/a%20b/c%2Bd");
    assert_eq!(fs.target("/", true).unwrap(), "/dav/me%20too/");
    assert_eq!(fs.path_of("/dav/me%20too/a%20b/c+d").unwrap().as_deref(), Some("/a b/c+d"));
    assert_eq!(fs.path_of("https://h/dav/me%20too/x/").unwrap().as_deref(), Some("/x"));
    assert_eq!(fs.path_of("/dav/me%20toolong/x").unwrap(), None);
    assert!(fs.path_of("/dav/me%20too/../etc").is_err());
    assert!(fs.target("/a/../../b", false).is_err());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Nobody,
    Basic,
    Digest,
    /// Digest MD5 only, beside a way Shellglow doesn't know.
    Md5,
}

#[derive(Default)]
struct Store {
    files: BTreeMap<String, (Vec<u8>, u32)>,
    folders: BTreeSet<String>,
    log: Vec<String>,
    /// Refuse bodies sent in pieces, as a server that needs the size does.
    no_chunks: bool,
    /// Give weak tags.
    weak: bool,
    /// Nonces handed out; the first runs out after one use.
    nonces: u32,
}

const BASE: &str = "/dav/me";

/// A small WebDAV server under `/dav/me`.
struct Server {
    store: Arc<Mutex<Store>>,
    port: u16,
}

impl Server {
    async fn start(sign: Sign) -> Self {
        let store = Arc::new(Mutex::new(Store::default()));
        lock(&store).folders.insert(String::new());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = store.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(Self::serve(socket, shared.clone(), sign));
            }
        });
        Self { store, port }
    }
    fn client(&self, password: Option<&str>) -> WebDavFs {
        let url = format!("http://127.0.0.1:{}{BASE}", self.port);
        let config = WebDavConfig::new(&url, "me", password.map(Secret::new));
        WebDavFs::new(config, direct_dial(), test_tls(false)).unwrap()
    }
    fn put(&self, path: &str, data: &[u8]) {
        let mut s = lock(&self.store);
        s.files.insert(path.into(), (data.to_vec(), 1));
    }
    fn log(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.store).log)
    }
    async fn serve(socket: tokio::net::TcpStream, store: Arc<Mutex<Store>>, sign: Sign) {
        let mut socket = BufReader::new(socket);
        loop {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                if socket.read_until(b'\n', &mut head).await.unwrap_or(0) == 0 {
                    return;
                }
            }
            let head = String::from_utf8(head).unwrap();
            let header = |name: &str| {
                head.lines().find_map(|l| {
                    let (n, v) = l.split_once(": ")?;
                    n.eq_ignore_ascii_case(name).then(|| v.to_string())
                })
            };
            let mut first = head.split(' ');
            let method = first.next().unwrap().to_string();
            let target = first.next().unwrap().to_string();
            let chunked = header("transfer-encoding").is_some();
            if chunked && lock(&store).no_chunks {
                let out = "HTTP/1.1 411 Length Required\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
                let _ = socket.write_all(out.as_bytes()).await;
                // Closed only once the client stops sending, as servers do, or the answer is lost.
                let mut rest = [0; 64 * 1024];
                while let Ok(Ok(n)) =
                    tokio::time::timeout(Duration::from_secs(2), socket.read(&mut rest)).await
                {
                    if n == 0 {
                        break;
                    }
                }
                return;
            }
            let body = if chunked {
                let mut body = Vec::new();
                loop {
                    let mut line = String::new();
                    socket.read_line(&mut line).await.unwrap();
                    let size = usize::from_str_radix(line.trim(), 16).unwrap();
                    let mut part = vec![0; size + 2];
                    socket.read_exact(&mut part).await.unwrap();
                    if size == 0 {
                        break body;
                    }
                    body.extend_from_slice(&part[..size]);
                }
            } else {
                let size: usize = header("content-length").map_or(0, |v| v.parse().unwrap());
                let mut body = vec![0; size];
                socket.read_exact(&mut body).await.unwrap();
                body
            };
            let (status, extra, answer) = Self::answer(&store, sign, &method, &target, &header, &body);
            let mut out = format!("HTTP/1.1 {status} X\r\n{extra}").into_bytes();
            if method == "HEAD" {
                out.extend_from_slice(b"\r\n");
            } else {
                out.extend_from_slice(format!("Content-Length: {}\r\n\r\n", answer.len()).as_bytes());
                out.extend_from_slice(&answer);
            }
            socket.write_all(&out).await.unwrap();
        }
    }
    fn signed(
        s: &mut Store,
        sign: Sign,
        method: &str,
        target: &str,
        auth: Option<String>,
    ) -> std::result::Result<(), String> {
        let digest_offer = |s: &mut Store| {
            s.nonces += 1;
            if sign == Sign::Md5 {
                return format!(
                    "WWW-Authenticate: Negotiate\r\nWWW-Authenticate: Digest realm=\"dav\", qop=\"auth\", nonce=\"n{}\", opaque=\"o\"\r\n",
                    s.nonces
                );
            }
            format!(
                "WWW-Authenticate: Digest realm=\"dav\", qop=\"auth\", algorithm=MD5, nonce=\"old\"\r\nWWW-Authenticate: Digest realm=\"dav\", qop=\"auth\", algorithm=SHA-256, nonce=\"n{}\", opaque=\"o\"\r\n",
                s.nonces
            )
        };
        match (sign, auth) {
            (Sign::Nobody, _) => Ok(()),
            (Sign::Basic, Some(a)) if a == "Basic bWU6c2VjcmV0" => Ok(()),
            (Sign::Basic, _) => Err("WWW-Authenticate: Basic realm=\"dav\"\r\n".into()),
            (Sign::Digest | Sign::Md5, Some(a)) => {
                let p = params(a.strip_prefix("Digest ").unwrap());
                let get =
                    |n: &str| p.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()).unwrap_or_default();
                let nonce = get("nonce");
                // The first nonce runs out after one request.
                if nonce != format!("n{}", s.nonces) || nonce == "n1" && get("nc") != "00000001" {
                    return Err(digest_offer(s));
                }
                assert_eq!(get("uri"), target);
                let c = Challenge {
                    algorithm: if sign == Sign::Md5 { Algorithm::Md5 } else { Algorithm::Sha256 },
                    realm: "dav".into(),
                    nonce,
                    opaque: Some("o".into()),
                    qop: true,
                    count: u32::from_str_radix(&get("nc"), 16).unwrap(),
                };
                let want = digest(&c, "me", &Secret::new("secret"), method, target, &get("cnonce"));
                if want == a { Ok(()) } else { Err(digest_offer(s)) }
            }
            (Sign::Digest | Sign::Md5, None) => Err(digest_offer(s)),
        }
    }
    fn answer(
        store: &Mutex<Store>,
        sign: Sign,
        method: &str,
        target: &str,
        header: &dyn Fn(&str) -> Option<String>,
        body: &[u8],
    ) -> (u16, String, Vec<u8>) {
        let mut s = lock(store);
        s.log.push(format!("{method} {target}"));
        if let Err(challenge) = Self::signed(&mut s, sign, method, target, header("authorization")) {
            return (401, challenge, Vec::new());
        }
        let Some(rest) = target.strip_prefix(BASE) else { return (404, String::new(), Vec::new()) };
        let path = decode(rest).trim_end_matches('/').to_string();
        let tag = |data: &[u8], n: u32, weak: bool| {
            let t = format!("\"{}-{n}\"", &hex(&Sha256::digest(data))[..8]);
            if weak { format!("W/{t}") } else { t }
        };
        let response = |path: &str, s: &Store| -> Option<String> {
            let href = format!("{BASE}{}", encode(path, true));
            if s.folders.contains(path) {
                return Some(format!(
                    "<d:response><d:href>{href}/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:getlastmodified>Wed, 28 Feb 2024 10:15:00 GMT</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat><d:propstat><d:prop><d:getcontentlength/><d:getetag/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response>"
                ));
            }
            let (data, n) = s.files.get(path)?;
            Some(format!(
                "<d:response><d:href>{href}</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>{}</d:getcontentlength><d:getlastmodified>Wed, 28 Feb 2024 10:15:00 GMT</d:getlastmodified><d:getetag>{}</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
                data.len(),
                tag(data, *n, s.weak).replace('"', "&quot;")
            ))
        };
        let exists = |p: &str, s: &Store| s.folders.contains(p) || s.files.contains_key(p);
        let parent_of = |p: &str| p.rsplit_once('/').map_or(String::new(), |(a, _)| a.to_string());
        let no = |status: u16| (status, String::new(), Vec::new());
        match method {
            "PROPFIND" => {
                assert!(std::str::from_utf8(body).unwrap().contains("getetag"));
                let Some(me) = response(&path, &s) else { return no(404) };
                let mut xml = format!(r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">{me}"#);
                if header("depth").as_deref() == Some("1") && s.folders.contains(&path) {
                    let inside: Vec<String> = s
                        .folders
                        .iter()
                        .chain(s.files.keys())
                        .filter(|p| !p.is_empty() && parent_of(p) == path)
                        .cloned()
                        .collect();
                    for p in inside {
                        xml += &response(&p, &s).unwrap();
                    }
                }
                (207, String::new(), (xml + "</d:multistatus>").into_bytes())
            }
            "GET" => {
                let Some((data, _)) = s.files.get(&path) else { return no(404) };
                match header("range") {
                    Some(r) => {
                        let from: usize =
                            r.trim_start_matches("bytes=").trim_end_matches('-').parse().unwrap();
                        if from >= data.len() {
                            return no(416);
                        }
                        (206, String::new(), data[from..].to_vec())
                    }
                    None => (200, String::new(), data.clone()),
                }
            }
            "PUT" => {
                if !s.folders.contains(&parent_of(&path)) {
                    return no(409);
                }
                if header("if-none-match").as_deref() == Some("*") && exists(&path, &s) {
                    return no(412);
                }
                let n = s.files.get(&path).map_or(1, |(_, n)| n + 1);
                s.files.insert(path, (body.to_vec(), n));
                no(201)
            }
            "MKCOL" => {
                if exists(&path, &s) {
                    return no(405);
                }
                if !s.folders.contains(&parent_of(&path)) {
                    return no(409);
                }
                s.folders.insert(path);
                no(201)
            }
            "DELETE" => {
                if !exists(&path, &s) {
                    return no(404);
                }
                let inside = format!("{path}/");
                s.files.retain(|p, _| *p != path && !p.starts_with(&inside));
                s.folders.retain(|p| *p != path && !p.starts_with(&inside));
                no(204)
            }
            "MOVE" | "COPY" => {
                let overwrite = header("overwrite").as_deref() == Some("T");
                assert!(overwrite && method == "MOVE" || header("overwrite").as_deref() == Some("F"));
                let destination = header("destination").unwrap();
                let at = destination.split_once(BASE).unwrap().1;
                let to = decode(at).trim_end_matches('/').to_string();
                if !exists(&path, &s) {
                    return no(404);
                }
                if exists(&to, &s) && !overwrite {
                    return no(412);
                }
                if !s.folders.contains(&parent_of(&to)) {
                    return no(409);
                }
                let inside = format!("{path}/");
                let moved = |p: &str| p == path || p.starts_with(&inside);
                let renamed = |p: &str| format!("{to}{}", &p[path.len()..]);
                let files: Vec<_> =
                    s.files.iter().filter(|(p, _)| moved(p)).map(|(p, v)| (p.clone(), v.clone())).collect();
                let folders: Vec<_> = s.folders.iter().filter(|p| moved(p)).cloned().collect();
                if method == "MOVE" {
                    s.files.retain(|p, _| !moved(p));
                    s.folders.retain(|p| !moved(p));
                }
                for (p, v) in files {
                    s.files.insert(renamed(&p), v);
                }
                for p in folders {
                    s.folders.insert(renamed(&p));
                }
                no(201)
            }
            _ => no(405),
        }
    }
}

fn names(entries: &[Entry]) -> Vec<String> {
    let mut n: Vec<String> = entries
        .iter()
        .map(|e| if e.kind == EntryKind::Folder { format!("{}/", e.name) } else { e.name.clone() })
        .collect();
    n.sort();
    n
}

#[tokio::test]
async fn folders_and_files_are_listed_read_and_looked_at() {
    let server = Server::start(Sign::Nobody).await;
    server.put("/notes.txt", b"hello world");
    lock(&server.store).folders.insert("/photos 2024".into());
    server.put("/photos 2024/a+b.jpg", b"jpg");
    let fs = server.client(None);
    assert_eq!(fs.home().await.unwrap(), "/");
    assert_eq!(names(&fs.list("/").await.unwrap()), ["notes.txt", "photos 2024/"]);
    assert_eq!(names(&fs.list("/photos 2024").await.unwrap()), ["a+b.jpg"]);
    let file = fs.stat("/notes.txt").await.unwrap();
    assert_eq!((file.kind, file.size, file.modified), (EntryKind::File, 11, Some(1_709_115_300)));
    assert_eq!(fs.stat("/").await.unwrap().kind, EntryKind::Folder);
    assert!(matches!(fs.stat("/nothing").await, Err(Error::NotFound(_))));
    assert!(matches!(fs.list("/notes.txt").await, Err(Error::Invalid(_))));
    assert_eq!(fs.read("/notes.txt", 0, 5).await.unwrap(), b"hello");
    // The answer begun is read on, without asking again.
    assert_eq!(fs.read("/notes.txt", 5, 100).await.unwrap(), b" world");
    assert_eq!(fs.read("/notes.txt", 11, 10).await.unwrap(), b"");
    assert_eq!(fs.read("/notes.txt", 6, 3).await.unwrap(), b"wor");
    let gets = server.log().into_iter().filter(|l| l.starts_with("GET")).count();
    assert_eq!(gets, 3);
}

#[tokio::test]
async fn files_are_written_whole_or_in_pieces() {
    let server = Server::start(Sign::Nobody).await;
    let fs = server.client(None);
    fs.write("/small.txt", 0, b"abc").await.unwrap();
    fs.write("/small.txt", 3, b"def").await.unwrap();
    assert!(matches!(fs.write("/small.txt", 2, b"x").await, Err(Error::Unsupported(_))));
    fs.finish_new("/small.txt", None).await.unwrap();
    assert_eq!(lock(&server.store).files["/small.txt"].0, b"abcdef");
    // Something there already: a new file doesn't replace it, a replacement does.
    fs.write("/small.txt", 0, b"new").await.unwrap();
    assert!(matches!(fs.finish_new("/small.txt", None).await, Err(Error::Invalid(_))));
    fs.write("/small.txt", 0, b"new").await.unwrap();
    fs.finish("/small.txt").await.unwrap();
    assert_eq!(lock(&server.store).files["/small.txt"].0, b"new");
    // Larger than is kept whole: sent in pieces as it is written.
    let piece = vec![7u8; WHOLE_UP_TO / 2 + 1];
    for (i, offset) in [0, piece.len(), 2 * piece.len()].into_iter().enumerate() {
        fs.write("/big.bin", offset as u64, &piece).await.unwrap();
        assert!(!lock(&server.store).files.contains_key("/big.bin"), "piece {i}");
    }
    fs.finish("/big.bin").await.unwrap();
    assert_eq!(lock(&server.store).files["/big.bin"].0.len(), 3 * piece.len());
    // It went under a hidden name, never listed, and was moved to its place once whole.
    assert!(server.log().iter().any(|l| l.starts_with("PUT /dav/me/.big.bin.shellglow-part")));
    assert_eq!(lock(&server.store).files.len(), 2);
    // A new file sent in pieces doesn't replace one that came meanwhile, and leaves nothing behind.
    let again = async {
        for offset in [0, piece.len(), 2 * piece.len()] {
            fs.write("/big.bin", offset as u64, &piece).await?;
        }
        assert_eq!(names(&fs.list("/").await?), ["big.bin", "small.txt"]);
        fs.finish_new("/big.bin", None).await
    };
    assert!(matches!(again.await, Err(Error::Invalid(_))));
    assert_eq!(lock(&server.store).files.len(), 2);
    // A server that needs the size first says so; nothing is left behind.
    lock(&server.store).no_chunks = true;
    let refused = async {
        for offset in [0, piece.len(), 2 * piece.len()] {
            fs.write("/too.bin", offset as u64, &piece).await?;
        }
        fs.finish("/too.bin").await
    };
    let got = refused.await;
    let Err(Error::Unsupported(said)) = got else { panic!("not refused: {got:?}") };
    assert!(said.contains("16 MiB"), "{said}");
    assert!(!lock(&server.store).files.contains_key("/too.bin"));
    fs.discard_unfinished("/too.bin").await.unwrap();
    assert!(matches!(fs.finish("/too.bin").await, Err(Error::Invalid(_))));
}

#[tokio::test]
async fn folders_names_and_copies_are_changed_by_the_server_itself() {
    let server = Server::start(Sign::Nobody).await;
    let fs = server.client(None);
    fs.mkdir("/docs").await.unwrap();
    assert!(matches!(fs.mkdir("/docs").await, Err(Error::Invalid(_))));
    assert!(matches!(fs.mkdir("/no/such").await, Err(Error::NotFound(_))));
    server.put("/docs/a.txt", b"a");
    server.put("/b.txt", b"b");
    fs.rename("/docs/a.txt", "/docs/c.txt").await.unwrap();
    // Taken: refused by the server, not looked at first.
    server.log();
    assert!(matches!(fs.rename_new("/b.txt", "/docs/c.txt").await, Err(Error::Invalid(_))));
    assert!(server.log().iter().any(|l| l.starts_with("MOVE")));
    fs.copy_within("/docs", "/docs copy").await.unwrap();
    assert!(matches!(fs.rename("/docs", "/docs/inside").await, Err(Error::Invalid(_))));
    assert_eq!(names(&fs.list("/docs copy").await.unwrap()), ["c.txt"]);
    fs.remove("/docs", true).await.unwrap();
    fs.remove("/b.txt", false).await.unwrap();
    assert_eq!(names(&fs.list("/").await.unwrap()), ["docs copy/"]);
    assert!(matches!(fs.remove("/", true).await, Err(Error::Denied(_))));
    assert!(matches!(fs.chmod("/docs copy", 0o644).await, Err(Error::Unsupported(_))));
    let caps = fs.capabilities();
    assert_eq!(caps.support(Capability::ExclusiveRename), crate::transfer::capability::Support::Yes);
    assert_ne!(caps.support(Capability::ConditionalReplace), crate::transfer::capability::Support::Yes);
}

#[tokio::test]
async fn versions_are_strong_only_with_a_strong_tag() {
    let server = Server::start(Sign::Nobody).await;
    server.put("/f", b"one");
    let fs = server.client(None);
    let v = fs.version("/f").await.unwrap();
    assert_eq!(v.strength, Strength::Strong);
    assert!(v.tag.as_deref().unwrap().starts_with('"'));
    lock(&server.store).weak = true;
    let w = fs.version("/f").await.unwrap();
    assert_ne!(w.strength, Strength::Strong);
}

#[tokio::test]
async fn basic_sign_in_is_sent_once_the_server_asks() {
    let server = Server::start(Sign::Basic).await;
    let fs = server.client(Some("secret"));
    assert!(fs.list("/").await.unwrap().is_empty());
    assert!(fs.list("/").await.unwrap().is_empty());
    // Asked once, then signed from the start.
    assert_eq!(server.log().len(), 3);
    let wrong = server.client(Some("wrong"));
    assert!(matches!(wrong.list("/").await, Err(Error::Auth(_))));
    let nobody = server.client(None);
    assert!(matches!(nobody.list("/").await, Err(Error::Auth(_))));
}

#[tokio::test]
async fn digest_sign_in_follows_nonces_that_run_out() {
    let server = Server::start(Sign::Digest).await;
    let fs = server.client(Some("secret"));
    fs.mkdir("/a").await.unwrap();
    // The first nonce ran out: the server gave a new one and the request went again.
    fs.mkdir("/b").await.unwrap();
    fs.mkdir("/c").await.unwrap();
    assert_eq!(names(&fs.list("/").await.unwrap()), ["a/", "b/", "c/"]);
    let wrong = server.client(Some("wrong"));
    assert!(matches!(wrong.list("/").await, Err(Error::Auth(_))));
}

#[tokio::test]
async fn digest_md5_is_used_when_the_server_offers_nothing_else() {
    let server = Server::start(Sign::Md5).await;
    let fs = server.client(Some("secret"));
    fs.mkdir("/a").await.unwrap();
    fs.mkdir("/b").await.unwrap();
    assert_eq!(names(&fs.list("/").await.unwrap()), ["a/", "b/"]);
    let wrong = server.client(Some("wrong"));
    assert!(matches!(wrong.list("/").await, Err(Error::Auth(_))));
}
