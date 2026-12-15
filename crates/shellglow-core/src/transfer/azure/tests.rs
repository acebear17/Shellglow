// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::transfer::net::{direct_dial, system_clock};
use crate::transfer::testing::test_tls;
use crate::transfer::web::decode;
use std::collections::{BTreeMap, BTreeSet};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// Azurite's own account, which every copy of it has.
const AZURITE_KEY: &str =
    "Eby8vdM02xNOcqFlqUwJPLlmEtlCDXJ1OUzFT50uSRZ6IFsuFq2UVErCz4I6tq/K1SZFPTOtr/KBHBeksoGMGw==";

fn names(v: Vec<Entry>) -> Vec<String> {
    v.into_iter().map(|e| e.name).collect()
}

/// Against a real Azurite, when `SHELLGLOW_AZURITE` names its blob address
/// (`http://127.0.0.1:10000/devstoreaccount1`). CI has none, so it returns at once there.
#[tokio::test]
async fn against_azurite_when_one_is_given() {
    let Ok(url) = std::env::var("SHELLGLOW_AZURITE") else { return };
    let mut config =
        AzureConfig::new("devstoreaccount1", Some(&url), AzureSignIn::AccountKey(Secret::new(AZURITE_KEY)));
    config.block_size = 5;
    let fs = AzureFs::new(config, direct_dial(), test_tls(false), system_clock()).unwrap();
    let c = format!("/t{}", std::process::id());
    fs.mkdir(&c).await.unwrap();
    assert!(fs.list("/").await.unwrap().iter().any(|e| format!("/{}", e.name) == c));
    fs.mkdir(&format!("{c}/dir")).await.unwrap();
    for (name, data) in [("small.txt", &b"hello"[..]), ("dir/big name+.txt", &b"0123456789abcdefghij!"[..])] {
        let p = format!("{c}/{name}");
        fs.write(&p, 0, data).await.unwrap();
        fs.finish_new(&p, None).await.unwrap();
        assert_eq!(fs.read(&p, 0, 100).await.unwrap(), data);
        fs.done_reading(&p).await;
        assert_eq!(fs.read(&p, 2, 100).await.unwrap(), &data[2..]);
        assert_eq!(fs.stat(&p).await.unwrap().size, data.len() as u64);
        assert_eq!(fs.version(&p).await.unwrap().strength, Strength::Strong);
    }
    assert_eq!(names(fs.list(&c).await.unwrap()), ["dir", "small.txt"]);
    assert_eq!(names(fs.list(&format!("{c}/dir")).await.unwrap()), ["big name+.txt"]);
    // A new file never replaces one that came meanwhile.
    fs.write(&format!("{c}/small.txt"), 0, b"x").await.unwrap();
    assert!(matches!(fs.finish_new(&format!("{c}/small.txt"), None).await, Err(Error::Invalid(_))));
    fs.discard_unfinished(&format!("{c}/small.txt")).await.unwrap();
    fs.copy_within(&format!("{c}/small.txt"), &format!("{c}/copy.txt")).await.unwrap();
    assert!(fs.copy_within(&format!("{c}/small.txt"), &format!("{c}/copy.txt")).await.is_err());
    fs.rename(&format!("{c}/dir"), &format!("{c}/moved")).await.unwrap();
    assert_eq!(names(fs.list(&c).await.unwrap()), ["moved", "copy.txt", "small.txt"]);
    assert_eq!(names(fs.list(&format!("{c}/moved")).await.unwrap()), ["big name+.txt"]);
    assert!(matches!(fs.remove(&c, true).await, Err(Error::Invalid(_))));
    fs.remove(&format!("{c}/moved"), true).await.unwrap();
    for p in ["copy.txt", "small.txt"] {
        fs.remove(&format!("{c}/{p}"), false).await.unwrap();
    }
    assert!(matches!(fs.stat(&format!("{c}/small.txt")).await, Err(Error::NotFound(_))));
    fs.remove(&c, true).await.unwrap();
    let wrong = AzureFs::new(
        AzureConfig::new("devstoreaccount1", Some(&url), AzureSignIn::AccountKey(Secret::new("AAAA"))),
        direct_dial(),
        test_tls(false),
        system_clock(),
    )
    .unwrap();
    let said = wrong.list("/").await;
    assert!(matches!(said, Err(Error::Auth(_))), "{said:?}");
}

/// An account SAS token for Azurite's account, as the portal would make one.
fn account_sas(expiry: &str) -> String {
    let fields = ["devstoreaccount1", "rwdlac", "b", "sco", "", expiry, "", "", API_VERSION, ""];
    let key = base64::engine::general_purpose::STANDARD.decode(AZURITE_KEY).unwrap();
    let text = fields.iter().map(|f| format!("{f}\n")).collect::<String>();
    let sig = base64::engine::general_purpose::STANDARD.encode(hmac(&key, text.as_bytes()));
    format!(
        "?sv={API_VERSION}&ss=b&srt=sco&sp=rwdlac&se={}&sig={}",
        encode(expiry, false),
        encode(&sig, false)
    )
}

#[tokio::test]
async fn against_azurite_with_a_sas_token_when_one_is_given() {
    let Ok(url) = std::env::var("SHELLGLOW_AZURITE") else { return };
    let sas = AzureSignIn::Sas(Secret::new(account_sas("2099-01-01T00:00:00Z")));
    let fs =
        AzureFs::new(AzureConfig::new("", Some(&url), sas), direct_dial(), test_tls(false), system_clock())
            .unwrap();
    let c = format!("/s{}", std::process::id());
    fs.mkdir(&c).await.unwrap();
    fs.write(&format!("{c}/a.txt"), 0, b"hello").await.unwrap();
    fs.finish(&format!("{c}/a.txt")).await.unwrap();
    // The copy's source carries the token too.
    fs.rename(&format!("{c}/a.txt"), &format!("{c}/b.txt")).await.unwrap();
    assert_eq!(names(fs.list(&c).await.unwrap()), ["b.txt"]);
    assert_eq!(fs.read(&format!("{c}/b.txt"), 0, 100).await.unwrap(), b"hello");
    fs.remove(&format!("{c}/b.txt"), false).await.unwrap();
    fs.remove(&c, true).await.unwrap();
    let old = AzureSignIn::Sas(Secret::new(account_sas("2001-01-01T00:00:00Z")));
    let fs =
        AzureFs::new(AzureConfig::new("", Some(&url), old), direct_dial(), test_tls(false), system_clock())
            .unwrap();
    let said = fs.list("/").await;
    assert!(matches!(said, Err(Error::Auth(_) | Error::Denied(_))), "{said:?}");
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// Checked against Azurite and against a second implementation, written apart from this one.
#[test]
fn shared_key_signatures_match_known_answers() {
    let key = Secret::new(AZURITE_KEY);
    let headers = pairs(&[
        ("x-ms-date", "Tue, 15 Dec 2026 12:00:00 GMT"),
        ("x-ms-version", "2023-11-03"),
        ("Range", "bytes=5-"),
        ("X-MS-Meta-Note", "  two   words "),
    ]);
    let query = pairs(&[("restype", "container"), ("comp", "list"), ("prefix", "a b/")]);
    let s = Signable {
        method: "GET",
        path: "/devstoreaccount1/box",
        query: &query,
        headers: &headers,
        length: 0,
    };
    assert_eq!(
        shared_key(&s, "devstoreaccount1", &key).unwrap(),
        "SharedKey devstoreaccount1:GFoRUwItoJMTvgprKjTcpbIQnqe8NTlazAAIyagtt3Y="
    );
    let s = Signable {
        method: "PUT",
        path: "/devstoreaccount1/box/a%20b.txt",
        query: &[],
        headers: headers.get(..2).unwrap(),
        length: 5,
    };
    assert_eq!(
        shared_key(&s, "devstoreaccount1", &key).unwrap(),
        "SharedKey devstoreaccount1:5v97D8qNDckoFVrsT1rceD3Q52IG1wzqLi/adDViDik="
    );
    assert!(matches!(shared_key(&s, "devstoreaccount1", &Secret::new("not a key!")), Err(Error::Auth(_))));
}

#[test]
fn small_things_azure_wants_just_so() {
    assert_eq!(http_date(1_797_336_000).unwrap(), "Tue, 15 Dec 2026 12:00:00 GMT");
    assert_eq!(http_date(0).unwrap(), "Thu, 01 Jan 1970 00:00:00 GMT");
    assert_eq!(block_id(1).len(), block_id(99_999).len());
    assert!(
        is_plain("http://127.0.0.1:10000/devstoreaccount1") && !is_plain("https://x.blob.core.windows.net")
    );
    assert!(matches!(AzureSignIn::chosen("", Secret::new("k")), Ok(AzureSignIn::AccountKey(_))));
    assert!(matches!(AzureSignIn::chosen("sas", Secret::new("k")), Ok(AzureSignIn::Sas(_))));
    // Ways added later are refused plainly by an older Shellglow.
    assert!(matches!(AzureSignIn::chosen("entra", Secret::new("k")), Err(Error::Unsupported(_))));
    let open = |account: &str, endpoint: Option<&str>, sign_in| {
        AzureFs::new(
            AzureConfig::new(account, endpoint, sign_in),
            direct_dial(),
            test_tls(false),
            system_clock(),
        )
    };
    let key = || AzureSignIn::AccountKey(Secret::new(AZURITE_KEY));
    let fs = open("acct", None, key()).unwrap();
    assert_eq!(fs.identity(), "azure_blob https://acct.blob.core.windows.net:443");
    assert_eq!(fs.path_of(("box", "a b/c+d")), "/box/a%20b/c%2Bd");
    assert!(open("", None, key()).is_err() && open("Not_An_Account", None, key()).is_err());
    assert!(open("", Some("http://h:1/acct"), key()).is_err());
    // A SAS token is taken as the portal gives it: alone, with its `?`, or in a whole address.
    for pasted in ["sv=1&sig=abc", "?sv=1&sig=abc", "https://acct.blob.core.windows.net/box?sv=1&sig=abc"] {
        let fs = open("", Some("http://h:1/acct"), AzureSignIn::Sas(Secret::new(pasted))).unwrap();
        assert_eq!(fs.sas.as_ref().unwrap().expose(), "sv=1&sig=abc");
        assert_eq!(fs.url_of(("box", "f")).as_str(), "http://h:1/acct/box/f?sv=1&sig=abc");
    }
    let unsigned = open("acct", None, AzureSignIn::Sas(Secret::new("sv=1&se=2")));
    assert!(matches!(unsigned, Err(Error::Auth(_))));
}

#[derive(Default)]
struct Store {
    containers: BTreeSet<String>,
    blobs: BTreeMap<(String, String), (Vec<u8>, u32)>,
    blocks: BTreeMap<(String, String, String), Vec<u8>>,
    log: Vec<String>,
    tags: u32,
    /// Answers 503 to this many requests first.
    busy: u32,
    /// A copy stays pending for this many looks, then ends as `copy_ends`.
    pending: u32,
    copy_ends: &'static str,
}

/// A small Azure: one account called `acct`, in the path as Azurite has it, two names per page of a listing.
/// Signed with Azurite's key, or with the SAS token `sv=1&sig=good`.
struct Server {
    store: Arc<Mutex<Store>>,
    port: u16,
}

impl Server {
    async fn start() -> Self {
        let store = Arc::new(Mutex::new(Store { copy_ends: "success", ..Store::default() }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = store.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(Self::serve(socket, shared.clone()));
            }
        });
        Self { store, port }
    }
    fn client(&self, sign_in: AzureSignIn) -> AzureFs {
        let url = format!("http://127.0.0.1:{}/acct", self.port);
        let account = if matches!(sign_in, AzureSignIn::AccountKey(_)) { "acct" } else { "" };
        let mut config = AzureConfig::new(account, Some(&url), sign_in);
        config.block_size = 4;
        AzureFs::new(config, direct_dial(), test_tls(false), system_clock()).unwrap()
    }
    fn keyed(&self) -> AzureFs {
        self.client(AzureSignIn::AccountKey(Secret::new(AZURITE_KEY)))
    }
    fn log(&self) -> Vec<String> {
        lock(&self.store).log.clone()
    }
    fn put(&self, container: &str, name: &str, data: &[u8]) {
        let mut s = lock(&self.store);
        s.containers.insert(container.into());
        s.tags += 1;
        let tag = s.tags;
        s.blobs.insert((container.into(), name.into()), (data.to_vec(), tag));
    }
    async fn serve(socket: tokio::net::TcpStream, store: Arc<Mutex<Store>>) {
        let mut socket = BufReader::new(socket);
        loop {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                if socket.read_until(b'\n', &mut head).await.unwrap_or(0) == 0 {
                    return;
                }
            }
            let head = String::from_utf8(head).unwrap();
            let mut lines = head.lines();
            let first: Vec<String> = lines.next().unwrap().split(' ').map(String::from).collect();
            let headers: Vec<(String, String)> = lines
                .filter_map(|l| l.split_once(": ").map(|(n, v)| (n.to_string(), v.to_string())))
                .collect();
            let size: usize = Self::header(&headers, "content-length").unwrap().parse().unwrap();
            let mut body = vec![0; size];
            socket.read_exact(&mut body).await.unwrap();
            let (method, target) = (first[0].as_str(), first[1].as_str());
            let (status, extra, answer) = Self::answer(&store, method, target, &headers, &body);
            let length = if method == "HEAD" { 0 } else { answer.len() };
            let mut out = format!("HTTP/1.1 {status} X\r\n{extra}").into_bytes();
            if !extra.to_ascii_lowercase().contains("content-length") {
                out.extend_from_slice(format!("Content-Length: {length}\r\n").as_bytes());
            }
            out.extend_from_slice(b"\r\n");
            if method != "HEAD" {
                out.extend_from_slice(&answer);
            }
            socket.write_all(&out).await.unwrap();
        }
    }
    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    fn error(status: u16, code: &str) -> (u16, String, Vec<u8>) {
        let xml = format!(
            "<?xml version=\"1.0\"?><Error><Code>{code}</Code><Message>{code} happened\nRequestId:1</Message></Error>"
        );
        (status, format!("x-ms-error-code: {code}\r\n"), xml.into_bytes())
    }
    fn answer(
        store: &Mutex<Store>,
        method: &str,
        target: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> (u16, String, Vec<u8>) {
        let mut s = lock(store);
        s.log.push(format!("{method} {target}"));
        if s.busy > 0 {
            s.busy -= 1;
            return Self::error(503, "ServerBusy");
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let query: Vec<(String, String)> = query
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (n, v) = p.split_once('=').unwrap_or((p, ""));
                (decode(n), decode(v))
            })
            .collect();
        let q = |name: &str| query.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
        let header = |name: &str| Self::header(headers, name);
        // Signed with the key, or carrying the token.
        if let Some(auth) = header("authorization") {
            let own: Vec<(String, String)> =
                query.iter().filter(|(n, _)| n != "sv" && n != "sig").cloned().collect();
            let signable = Signable { method, path, query: &own, headers, length: body.len() };
            if shared_key(&signable, "acct", &Secret::new(AZURITE_KEY)).unwrap() != auth {
                return Self::error(403, "AuthenticationFailed");
            }
        } else if q("sig") != Some("good") {
            return Self::error(403, "AuthenticationFailed");
        }
        assert_eq!(header("x-ms-version"), Some(API_VERSION));
        let rest = path.strip_prefix("/acct/").unwrap();
        let (container, name) = rest.split_once('/').unwrap_or((rest, ""));
        let (container, name) = (decode(container), decode(name));
        let key = (container.clone(), name.clone());
        let none_match = header("if-none-match") == Some("*");
        if container.is_empty() {
            let mut xml = String::from("<EnumerationResults><Containers>");
            for c in &s.containers {
                xml.push_str(&format!("<Container><Name>{c}</Name><Properties><Last-Modified>Tue, 15 Dec 2026 12:00:00 GMT</Last-Modified></Properties></Container>"));
            }
            xml.push_str("</Containers><NextMarker/></EnumerationResults>");
            return (200, String::new(), xml.into_bytes());
        }
        if name.is_empty() && q("comp") == Some("list") {
            if !s.containers.contains(&container) {
                return Self::error(404, "ContainerNotFound");
            }
            let prefix = q("prefix").unwrap_or_default();
            let by_folder = q("delimiter") == Some("/");
            let mut items: BTreeMap<String, bool> = BTreeMap::new();
            for (c, n) in s.blobs.keys() {
                let Some(rest) = n.strip_prefix(prefix).filter(|_| *c == container) else { continue };
                match rest.find('/').filter(|_| by_folder) {
                    Some(i) => items.insert(format!("{prefix}{}", &rest[..=i]), true),
                    None => items.insert(n.clone(), false),
                };
            }
            let marker = q("marker").unwrap_or_default();
            let most: usize = q("maxresults").unwrap().parse::<usize>().unwrap().min(2);
            let after: Vec<_> = items.into_iter().filter(|(n, _)| n.as_str() > marker).collect();
            let mut xml = String::from("<EnumerationResults><Blobs>");
            for (n, is_prefix) in after.iter().take(most) {
                if *is_prefix {
                    xml.push_str(&format!("<BlobPrefix><Name>{}</Name></BlobPrefix>", escape(n)));
                } else {
                    let (data, _) = &s.blobs[&(container.clone(), n.clone())];
                    xml.push_str(&format!("<Blob><Name>{}</Name><Properties><Last-Modified>Tue, 15 Dec 2026 12:00:00 GMT</Last-Modified><Content-Length>{}</Content-Length></Properties></Blob>", escape(n), data.len()));
                }
            }
            let next = if after.len() > most { after[most - 1].0.clone() } else { String::new() };
            xml.push_str(&format!("</Blobs><NextMarker>{}</NextMarker></EnumerationResults>", escape(&next)));
            return (200, String::new(), xml.into_bytes());
        }
        if name.is_empty() && q("restype") == Some("container") {
            return match method {
                "PUT" if s.containers.contains(&container) => Self::error(409, "ContainerAlreadyExists"),
                "PUT" => {
                    s.containers.insert(container);
                    (201, String::new(), Vec::new())
                }
                "DELETE" => {
                    s.containers.remove(&container);
                    s.blobs.retain(|(c, _), _| *c != container);
                    (202, String::new(), Vec::new())
                }
                _ => Self::error(400, "Unexpected"),
            };
        }
        if !s.containers.contains(&container) {
            return Self::error(404, "ContainerNotFound");
        }
        let exists = s.blobs.contains_key(&key);
        match (method, q("comp")) {
            ("PUT", Some("block")) => {
                s.blocks.insert((container, name, q("blockid").unwrap().to_string()), body.to_vec());
                (201, String::new(), Vec::new())
            }
            ("PUT", Some("blocklist")) => {
                if none_match && exists {
                    return Self::error(409, "BlobAlreadyExists");
                }
                let list = Xml::parse(body).unwrap();
                let mut data = Vec::new();
                for id in list.each("Latest") {
                    data.extend(
                        s.blocks.remove(&(container.clone(), name.clone(), id.text.clone())).unwrap(),
                    );
                }
                s.tags += 1;
                let tag = s.tags;
                s.blobs.insert(key, (data, tag));
                (201, String::new(), Vec::new())
            }
            ("PUT", _) if header("x-ms-copy-source").is_some() => {
                if none_match && exists {
                    return Self::error(409, "BlobAlreadyExists");
                }
                let source = header("x-ms-copy-source").unwrap();
                let (from, from_query) = source.split_once('?').unwrap_or((source, ""));
                assert_eq!(header("authorization").is_none(), from_query.contains("sig=good"), "{source}");
                let from = from.split_once("/acct/").unwrap().1;
                let (fc, fname) = from.split_once('/').unwrap();
                let Some(found) = s.blobs.get(&(decode(fc), decode(fname))).cloned() else {
                    return Self::error(404, "CannotVerifyCopySource");
                };
                s.tags += 1;
                let tag = s.tags;
                s.blobs.insert(key, (found.0, tag));
                let status = if s.pending > 0 { "pending" } else { s.copy_ends };
                (202, format!("x-ms-copy-status: {status}\r\nx-ms-copy-id: c1\r\n"), Vec::new())
            }
            ("PUT", _) => {
                assert_eq!(header("x-ms-blob-type"), Some("BlockBlob"));
                if none_match && exists {
                    return Self::error(409, "BlobAlreadyExists");
                }
                s.tags += 1;
                let tag = s.tags;
                s.blobs.insert(key, (body.to_vec(), tag));
                (201, String::new(), Vec::new())
            }
            ("DELETE", _) if exists => {
                s.blobs.remove(&key);
                (202, String::new(), Vec::new())
            }
            ("HEAD" | "GET", _) if exists => {
                let (data, tag) = s.blobs[&key].clone();
                let mut extra =
                    format!("ETag: \"0x{tag}\"\r\nLast-Modified: Tue, 15 Dec 2026 12:00:00 GMT\r\n");
                if s.pending > 0 {
                    s.pending -= 1;
                    extra.push_str("x-ms-copy-status: pending\r\n");
                } else {
                    extra.push_str(&format!("x-ms-copy-status: {}\r\n", s.copy_ends));
                }
                let from: usize = header("range")
                    .map_or(0, |r| r.trim_start_matches("bytes=").trim_end_matches('-').parse().unwrap());
                if from > data.len() {
                    return Self::error(416, "InvalidRange");
                }
                let part = data[from..].to_vec();
                if method == "HEAD" {
                    extra.push_str(&format!("Content-Length: {}\r\n", data.len()));
                }
                (if from > 0 { 206 } else { 200 }, extra, part)
            }
            _ => Self::error(404, "BlobNotFound"),
        }
    }
}

#[tokio::test]
async fn folders_and_files_are_listed_across_pages() {
    let server = Server::start().await;
    for name in ["a.txt", "b/1", "b/2", "c/", "d.txt", "e.txt"] {
        server.put("box", name, b"12345");
    }
    server.put("box", ".x.txt.shellglow-part", b"half");
    server.put("other", "f", b"");
    let fs = server.keyed();
    assert_eq!(names(fs.list("/").await.unwrap()), ["box", "other"]);
    // Folders first, then files; the one being written is not there yet.
    assert_eq!(names(fs.list("/box").await.unwrap()), ["b", "c", "a.txt", "d.txt", "e.txt"]);
    assert_eq!(names(fs.list("/box/b").await.unwrap()), ["1", "2"]);
    // A folder made here has a marker, which isn't a file in it.
    assert!(fs.list("/box/c").await.unwrap().is_empty());
    let pages = server.log().iter().filter(|l| l.contains("comp=list") && l.contains("/box?")).count();
    assert!(pages >= 3, "{:?}", server.log());
    assert_eq!(fs.stat("/box/b").await.unwrap().kind, EntryKind::Folder);
    let file = fs.stat("/box/a.txt").await.unwrap();
    assert_eq!((file.kind, file.size, file.modified), (EntryKind::File, 5, Some(1_797_336_000)));
    assert!(matches!(fs.stat("/box/nothing").await, Err(Error::NotFound(_))));
    assert!(matches!(fs.list("/gone").await, Err(Error::NotFound(_))));
    let v = fs.version("/box/a.txt").await.unwrap();
    assert_eq!((v.strength, v.tag.as_deref()), (Strength::Strong, Some("\"0x1\"")));
}

#[tokio::test]
async fn files_go_up_whole_or_in_blocks_and_come_back_from_anywhere() {
    let server = Server::start().await;
    server.put("box", "keep", b"");
    let fs = server.keyed();
    fs.write("/box/small", 0, b"abc").await.unwrap();
    fs.finish("/box/small").await.unwrap();
    // Blocks of at least four bytes: one sent with each of the first writes, the rest at the end, then the list.
    fs.write("/box/big", 0, b"0123456").await.unwrap();
    fs.write("/box/big", 7, b"789abcd").await.unwrap();
    fs.write("/box/big", 14, b"!").await.unwrap();
    fs.finish_new("/box/big", Some(0o600)).await.unwrap();
    let log = server.log();
    assert_eq!(log.iter().filter(|l| l.ends_with("comp=block")).count(), 3, "{log:?}");
    assert_eq!(log.iter().filter(|l| l.contains("comp=blocklist")).count(), 1, "{log:?}");
    assert_eq!(fs.read("/box/big", 0, 5).await.unwrap(), b"01234");
    assert_eq!(fs.read("/box/big", 5, 100).await.unwrap(), b"56789abcd!");
    assert_eq!(fs.read("/box/big", 15, 100).await.unwrap(), b"");
    assert_eq!(fs.read("/box/small", 1, 100).await.unwrap(), b"bc");
    // A write can't start part-way, and one given up is gone.
    assert!(matches!(fs.write("/box/other", 3, b"x").await, Err(Error::Unsupported(_))));
    fs.write("/box/gone", 0, b"x").await.unwrap();
    fs.discard_unfinished("/box/gone").await.unwrap();
    assert!(fs.finish("/box/gone").await.is_err());
    assert!(matches!(fs.stat("/box/gone").await, Err(Error::NotFound(_))));
    // A new file never replaces one that came meanwhile, whole or in blocks.
    for data in [&b"xy"[..], b"0123456789"] {
        fs.write("/box/small", 0, data).await.unwrap();
        let said = fs.finish_new("/box/small", None).await;
        assert!(matches!(&said, Err(Error::Invalid(m)) if m.contains("already exists")), "{said:?}");
        fs.discard_unfinished("/box/small").await.unwrap();
    }
    assert_eq!(fs.read("/box/small", 0, 100).await.unwrap(), b"abc");
}

#[tokio::test]
async fn copies_wait_for_the_server_and_never_replace() {
    let server = Server::start().await;
    server.put("box", "a", b"hello");
    server.put("box", "dir/1", b"one");
    server.put("box", "dir/2", b"two");
    let fs = server.keyed();
    lock(&server.store).pending = 2;
    fs.copy_within("/box/a", "/box/b").await.unwrap();
    assert_eq!(fs.read("/box/b", 0, 100).await.unwrap(), b"hello");
    assert!(matches!(fs.copy_within("/box/a", "/box/b").await, Err(Error::Invalid(_))));
    assert!(matches!(fs.copy_within("/box/a", "/box/dir").await, Err(Error::Invalid(_))));
    fs.rename("/box/dir", "/box/moved").await.unwrap();
    assert_eq!(names(fs.list("/box").await.unwrap()), ["moved", "a", "b"]);
    assert_eq!(names(fs.list("/box/moved").await.unwrap()), ["1", "2"]);
    assert!(matches!(fs.rename("/box/a", "/box/b").await, Err(Error::Invalid(_))));
    assert!(matches!(fs.rename("/box/moved", "/box/moved/in").await, Err(Error::Invalid(_))));
    // A copy that fails on the server leaves nothing behind.
    lock(&server.store).copy_ends = "failed";
    assert!(matches!(fs.copy_within("/box/a", "/box/c").await, Err(Error::Protocol(_))));
    lock(&server.store).copy_ends = "success";
    assert!(matches!(fs.stat("/box/c").await, Err(Error::NotFound(_))));
}

#[tokio::test]
async fn containers_folders_and_removing() {
    let server = Server::start().await;
    let fs = server.keyed();
    fs.mkdir("/box").await.unwrap();
    assert!(matches!(fs.mkdir("/box").await, Err(Error::Invalid(_))));
    fs.mkdir("/box/dir").await.unwrap();
    assert_eq!(names(fs.list("/box").await.unwrap()), ["dir"]);
    assert!(matches!(fs.write("/a.txt", 0, b"x").await, Err(Error::Invalid(_))));
    server.put("box", "dir/f", b"x");
    // A container goes only once empty: Azure would take everything in it.
    assert!(matches!(fs.remove("/box", true).await, Err(Error::Invalid(_))));
    fs.remove("/box/dir", true).await.unwrap();
    assert!(fs.list("/box").await.unwrap().is_empty());
    assert!(matches!(fs.remove("/", true).await, Err(Error::Denied(_))));
    fs.remove("/box", true).await.unwrap();
    assert!(fs.list("/").await.unwrap().is_empty());
    assert!(matches!(fs.chmod("/box/x", 0o644).await, Err(Error::Unsupported(_))));
}

#[tokio::test]
async fn sign_in_failures_are_said_without_the_token() {
    let server = Server::start().await;
    server.put("box", "a", b"hello");
    let fs = server.client(AzureSignIn::Sas(Secret::new("?sv=1&sig=good")));
    assert_eq!(names(fs.list("/box").await.unwrap()), ["a"]);
    fs.rename("/box/a", "/box/b").await.unwrap();
    let wrong = server.client(AzureSignIn::Sas(Secret::new("sv=1&sig=secret-and-wrong")));
    let said = wrong.list("/box").await.unwrap_err();
    assert!(matches!(said, Error::Auth(_)), "{said:?}");
    assert!(!format!("{said:?}").contains("secret-and-wrong"));
    let wrong = server.client(AzureSignIn::AccountKey(Secret::new("AAAA")));
    let said = wrong.stat("/box/b").await.unwrap_err();
    assert!(matches!(said, Error::Auth(_)), "{said:?}");
    // A busy server is waited for.
    lock(&server.store).busy = 2;
    assert_eq!(server.keyed().read("/box/b", 0, 10).await.unwrap(), b"hello");
}
