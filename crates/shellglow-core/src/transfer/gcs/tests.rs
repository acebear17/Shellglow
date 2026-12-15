// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::fs::{EntryKind, FileSystem};
use crate::transfer::net::direct_dial;
use crate::transfer::testing::test_tls;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// A key made for these tests alone: it opens nothing.
const TEST_KEY: &str = concat!(
    "-----BEGIN PRIVATE KEY-----\n",
    "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQDPgBYfB0+MGCPD\n",
    "scZ0Xnuct17BW+L3SokyHvdWRcf/xvgWfTFmrZ74a1Fx1OyEshumYiicfTqsPFWi\n",
    "aVReZBFdP8sct4B2POv271y0RnU9MNBneGdaLz36ZSeyP3ZzWsq1flYvYB4pnMF0\n",
    "9qJAfwWRyHUMfVjKlz/8SP0UBdAECQ/QJmGgv6k4O0tmBnsdwpc3Wvk/jdUSzjup\n",
    "xs5qEfkxj7fgzI9OaZgaJ+C3PD7fWauFQ5HlVROfdJJPzaZQUkC8z5zmwtn3dsSl\n",
    "TdD143NmgKPpadRKBQiWhJcqv2gmaky0LS2dOAIpeUvwu3uPhM/JDENJe2meN0UO\n",
    "J9cIay+tAgMBAAECggEACsQGQctfDvF0r5NSbNi3GKEx7x3Nl498MUfGhOkfcI+Z\n",
    "8Q7DSKTC7fghdGK798GG6jnHCiF8MRH7Tm8hE7mk5f3ok5+YsGnGQ1xVZrwOGqPk\n",
    "+C1YzWbMlCh56AdfZapFAKgioBggUH/j0KX4Mpj0iMUJ/6EkQXSZ+wStbsPDcGYQ\n",
    "63oE+50vSpSkuSydBSBZa+sVlglrUfy7x1yMDUWi8DfGOocG8FTZtJCS17A8sOKl\n",
    "CrxNRWSPADPNMtt+PUhoaIzWLPst78PotKioSN85dYIQbv4zzqJ/OsRUxzxSaDmE\n",
    "Gp9wUNeakdGa1kABdadV+UJGNomCFDeAYPOi7xUNGQKBgQD/XewJeFacEYV0U8jd\n",
    "hJtuqO328AH0RruqCqpDwr3XLsYUSMFekTiMkjc8qQEP1obb7I1Hr1d4VcnWJSPC\n",
    "6eW13JrBWtsrbIxmSkFNWRTbqfC3lOdzNwhQ0nqT21J4TDBrjlcWyNSgqF/fSd+V\n",
    "vrvgDu0PXaB5GNtvwMtvARLeFQKBgQDQA8i8qHavjCqlc3NWlURA/HWquN/uBHDZ\n",
    "Bo1jC/AKJ8amfRcINO9kAGF3v1KgWnet+GpmA+/C8fh6WjtINaUNDYylWjm3BErV\n",
    "kez9xBthh7U217ogad26XLhD09nBfXBOpQOphvDuF70XD0IpVmGOPXGz0CuG993Z\n",
    "clOWXwUJOQKBgENDC97asYVeIBap0uh1+zLEkBlQ0lLzJo79TCeY7cP17/p7x2MP\n",
    "QSPVh3MU2NDBIrhesD/HcXSitA0Rrz+xt+2U87YmJkBj0P9IY7bp1dKeCmdwcx4n\n",
    "yqrvJZY4WJqTBtXtogbAUzEV6Fq57IhWusmjZNF9Sb1bzMC8uVi9oaiZAoGAOVah\n",
    "sac6N/+KDds6EsbIbqVoheu6BjEBLkGJHaE/xHzcXC4k+CUnS8hzFYAOdZcaYEEW\n",
    "ixJQt8rdNFTE/I2U9nkiqL2rJRCw1BgKXJT++y5ePETQ0Hh+Hw3J2SB/aL98AqGn\n",
    "1cYViXvPqpiRIzXlZED5o5ghN24BoBvMgKmmiLkCgYEAxD5MPyxnc7jq7E1nJ1C8\n",
    "cK7S4Yfl+aHw0Kzm7LA4A1mkZZ+LMdIxkemRI3fLae06VUSORW6/aeqooPDjk7ea\n",
    "68funMN8hSMMjoRMC7+9pIbz9s2y7xRoodOY6WEZQiDy8sPRsABewT3Nf2JKyCyy\n",
    "EGVfME39wJNMQ4QskduTFtY=\n",
    "-----END PRIVATE KEY-----\n",
);
/// Its public half (PKCS #1), which the fake token server checks signatures with.
const TEST_PUBLIC: &str = "MIIBCgKCAQEAz4AWHwdPjBgjw7HGdF57nLdewVvi90qJMh73VkXH/8b4Fn0xZq2e+GtRcdTshLIbpmIonH06rDxVomlUXmQRXT/LHLeAdjzr9u9ctEZ1PTDQZ3hnWi89+mUnsj92c1rKtX5WL2AeKZzBdPaiQH8Fkch1DH1Yypc//Ej9FAXQBAkP0CZhoL+pODtLZgZ7HcKXN1r5P43VEs47qcbOahH5MY+34MyPTmmYGifgtzw+31mrhUOR5VUTn3SST82mUFJAvM+c5sLZ93bEpU3Q9eNzZoCj6WnUSgUIloSXKr9oJmpMtC0tnTgCKXlL8Lt7j4TPyQxDSXtpnjdFDifXCGsvrQIDAQAB";

fn key_file(token_uri: &str) -> Secret {
    let json = serde_json::json!({
        "type": "service_account",
        "project_id": "proj",
        "private_key_id": "kid1",
        "private_key": TEST_KEY,
        "client_email": "robot@proj.iam.gserviceaccount.com",
        "token_uri": token_uri,
    });
    // Pretty, as Google gives it: the lines between fields stay when it is pasted.
    Secret::new(serde_json::to_string_pretty(&json).unwrap())
}

fn verify(jwt: &str) -> serde_json::Value {
    let (text, signature) = jwt.rsplit_once('.').unwrap();
    let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let public = base64::engine::general_purpose::STANDARD.decode(TEST_PUBLIC).unwrap();
    ring::signature::UnparsedPublicKey::new(&ring::signature::RSA_PKCS1_2048_8192_SHA256, public)
        .verify(text.as_bytes(), &url.decode(signature).unwrap())
        .expect("signed with the key");
    let (head, claims) = text.split_once('.').unwrap();
    let head: serde_json::Value = serde_json::from_slice(&url.decode(head).unwrap()).unwrap();
    assert_eq!((head["alg"].as_str(), head["kid"].as_str()), (Some("RS256"), Some("kid1")));
    serde_json::from_slice(&url.decode(claims).unwrap()).unwrap()
}

#[test]
fn the_token_asked_for_is_signed_with_the_key() {
    let account = ServiceAccount::read(&key_file("https://oauth2.googleapis.com/token")).unwrap();
    let claims = verify(&account.assertion(1_000).unwrap());
    assert_eq!(claims["iss"], "robot@proj.iam.gserviceaccount.com");
    assert_eq!(claims["aud"], "https://oauth2.googleapis.com/token");
    assert_eq!(claims["scope"], SCOPE);
    assert_eq!((claims["iat"].as_i64(), claims["exp"].as_i64()), (Some(1_000), Some(4_600)));
    assert_eq!(account.project, "proj");
}

#[test]
fn what_is_pasted_is_checked_before_anything_is_sent() {
    for wrong in ["", "{}", "not json", r#"{"type":"authorized_user","client_email":"a"}"#] {
        assert!(matches!(ServiceAccount::read(&Secret::new(wrong)), Err(Error::Auth(_))), "{wrong}");
    }
    let broken = key_file("x").expose().replace("MII", "AAA");
    assert!(matches!(ServiceAccount::read(&Secret::new(broken)), Err(Error::Auth(_))));
    // A token is never asked for without encryption, except from this computer.
    let account = ServiceAccount::read(&key_file("http://example.com/token")).unwrap();
    let clock = crate::transfer::net::system_clock();
    let refused = Tokens::new(account, direct_dial(), test_tls(false), clock, Duration::from_secs(5));
    assert!(matches!(refused, Err(Error::Invalid(_))));
    assert!(matches!(GcsSignIn::chosen("", "GOOG1", Secret::new("s")), Ok(GcsSignIn::HmacKeys { .. })));
    assert!(matches!(
        GcsSignIn::chosen("service_account", "", Secret::new("s")),
        Ok(GcsSignIn::ServiceAccount(_))
    ));
    assert!(matches!(GcsSignIn::chosen("browser", "", Secret::new("s")), Err(Error::Unsupported(_))));
}

#[derive(Default)]
struct Store {
    objects: BTreeMap<String, Vec<u8>>,
    log: Vec<String>,
    /// Access tokens handed out.
    exchanges: u32,
    /// The next request with a token is refused once, as Google does when one was withdrawn.
    refuse_once: bool,
    /// Every request with a token is refused, as when the key was taken away.
    refuse_all: bool,
}

/// A small Google: a token endpoint at `/token` and buckets beside it, one bucket called `box`.
struct Server {
    store: Arc<Mutex<Store>>,
    port: u16,
}

impl Server {
    async fn start() -> Self {
        let store = Arc::new(Mutex::new(Store::default()));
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
    fn log(&self) -> Vec<String> {
        self.store.lock().unwrap().log.clone()
    }
    fn open(&self, sign_in: GcsSignIn, clock: Clock) -> S3Fs {
        let url = format!("http://127.0.0.1:{}", self.port);
        let mut config = GcsConfig::new(sign_in, Some(&url));
        config.timeout = Duration::from_secs(5);
        open(config, direct_dial(), test_tls(false), clock).unwrap()
    }
    fn account(&self) -> GcsSignIn {
        GcsSignIn::ServiceAccount(key_file(&format!("http://127.0.0.1:{}/token", self.port)))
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
                .filter_map(|l| l.split_once(": ").map(|(n, v)| (n.to_ascii_lowercase(), v.to_string())))
                .collect();
            let header = |n: &str| headers.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
            let size: usize = header("content-length").unwrap().parse().unwrap();
            let mut body = vec![0; size];
            socket.read_exact(&mut body).await.unwrap();
            let (status, extra, answer) = Self::answer(&store, &first[0], &first[1], &header, &body);
            let length = if first[0] == "HEAD" { 0 } else { answer.len() };
            let mut out =
                format!("HTTP/1.1 {status} X\r\n{extra}Content-Length: {length}\r\n\r\n").into_bytes();
            if first[0] != "HEAD" {
                out.extend_from_slice(&answer);
            }
            socket.write_all(&out).await.unwrap();
        }
    }
    fn answer(
        store: &Mutex<Store>,
        method: &str,
        target: &str,
        header: &dyn Fn(&str) -> Option<String>,
        body: &[u8],
    ) -> (u16, String, Vec<u8>) {
        let mut s = store.lock().unwrap();
        s.log.push(format!("{method} {target}"));
        if target == "/token" {
            let form = String::from_utf8(body.to_vec()).unwrap();
            let assertion = form.split_once("&assertion=").unwrap().1;
            assert!(form.starts_with("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer"));
            verify(assertion);
            s.exchanges += 1;
            let json = format!(
                r#"{{"access_token":"tok-{}","expires_in":3599,"token_type":"Bearer"}}"#,
                s.exchanges
            );
            return (200, String::new(), json.into_bytes());
        }
        let auth = header("authorization").unwrap_or_default();
        if auth.starts_with("Bearer ") {
            // A token stands alone: nothing signed as S3 goes with it.
            assert!(header("x-amz-date").is_none() && header("x-amz-content-sha256").is_none());
            let current = format!("Bearer tok-{}", s.exchanges);
            if auth != current || std::mem::take(&mut s.refuse_once) || s.refuse_all {
                return (401, String::new(), b"<Error><Code>AuthenticationRequired</Code></Error>".to_vec());
            }
        } else {
            assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=GOOG1/"), "{auth}");
            assert!(auth.contains("/auto/s3/aws4_request"), "{auth}");
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        match (method, path) {
            ("GET", "/") => (
                200,
                String::new(),
                b"<ListAllMyBucketsResult><Buckets><Bucket><Name>box</Name></Bucket></Buckets></ListAllMyBucketsResult>"
                    .to_vec(),
            ),
            ("PUT", "/new") => {
                assert!(body.is_empty(), "Google takes no location");
                let project = header("x-goog-project-id").unwrap_or_default();
                (200, format!("x-project: {project}\r\n"), Vec::new())
            }
            ("GET", "/box") => {
                assert!(query.contains("list-type=2"));
                let prefix = query
                    .split('&')
                    .find_map(|p| p.strip_prefix("prefix="))
                    .map(crate::transfer::web::decode)
                    .unwrap_or_default();
                let mut xml = String::from("<ListBucketResult>");
                for (k, v) in s.objects.iter().filter(|(k, _)| k.starts_with(&prefix)) {
                    xml.push_str(&format!("<Contents><Key>{k}</Key><Size>{}</Size></Contents>", v.len()));
                }
                xml.push_str("<IsTruncated>false</IsTruncated></ListBucketResult>");
                (200, String::new(), xml.into_bytes())
            }
            ("PUT", _) => {
                let key = path.trim_start_matches("/box/").to_string();
                let data = match header("x-goog-copy-source") {
                    Some(from) => s.objects[from.trim_start_matches("/box/")].clone(),
                    None => {
                        assert!(header("x-amz-copy-source").is_none());
                        body.to_vec()
                    }
                };
                s.objects.insert(key, data);
                (200, "ETag: \"e\"\r\n".into(), b"<CopyObjectResult/>".to_vec())
            }
            ("HEAD" | "GET", _) => match s.objects.get(path.trim_start_matches("/box/")) {
                Some(data) => (200, "ETag: \"e\"\r\nx-goog-hash: x\r\n".to_string(), data.clone()),
                None => (404, String::new(), b"<Error><Code>NoSuchKey</Code></Error>".to_vec()),
            },
            ("DELETE", _) => {
                s.objects.remove(path.trim_start_matches("/box/"));
                (204, String::new(), Vec::new())
            }
            _ => (400, String::new(), b"<Error><Code>Unexpected</Code></Error>".to_vec()),
        }
    }
}

#[tokio::test]
async fn a_service_account_signs_in_and_its_token_is_renewed() {
    let server = Server::start().await;
    let now = Arc::new(AtomicI64::new(1_797_336_000));
    let clock: Clock = {
        let now = now.clone();
        Arc::new(move || now.load(Ordering::SeqCst))
    };
    let fs = server.open(server.account(), clock);
    assert_eq!(
        (fs.protocol(), fs.identity().as_str()),
        ("gcs", format!("gcs http://127.0.0.1:{}", server.port).as_str())
    );
    let names = |v: Vec<crate::fs::Entry>| v.into_iter().map(|e| e.name).collect::<Vec<_>>();
    assert_eq!(names(fs.list("/").await.unwrap()), ["box"]);
    fs.write("/box/a.txt", 0, b"hello").await.unwrap();
    fs.finish("/box/a.txt").await.unwrap();
    // One token serves every request while it has time left.
    assert_eq!(server.store.lock().unwrap().exchanges, 1);
    // Close to its end, a new one is fetched first.
    now.fetch_add(3_400, Ordering::SeqCst);
    fs.copy_within("/box/a.txt", "/box/b.txt").await.unwrap();
    assert_eq!(server.store.lock().unwrap().exchanges, 2);
    // One the server stops taking is replaced at once.
    server.store.lock().unwrap().refuse_once = true;
    assert_eq!(fs.read("/box/b.txt", 0, 100).await.unwrap(), b"hello");
    assert_eq!(server.store.lock().unwrap().exchanges, 3);
    assert_eq!(fs.stat("/box/b.txt").await.unwrap().kind, EntryKind::File);
    // New buckets go in the key's project, where Google chooses.
    fs.mkdir("/new").await.unwrap();
    let log = server.log();
    assert_eq!(log.iter().filter(|l| *l == "POST /token").count(), 3, "{log:?}");
}

#[tokio::test]
async fn a_refused_key_is_said_plainly() {
    let server = Server::start().await;
    let fs = server.open(server.account(), crate::transfer::net::system_clock());
    fs.list("/").await.unwrap();
    // A token refused even when new is the key's fault, not the token's.
    server.store.lock().unwrap().refuse_all = true;
    let said = fs.list("/").await.unwrap_err();
    assert!(matches!(said, Error::Auth(_)), "{said:?}");
}

#[tokio::test]
async fn hmac_keys_sign_as_s3_with_googles_region() {
    let server = Server::start().await;
    let keys = GcsSignIn::chosen("hmac", "GOOG1", Secret::new("secret")).unwrap();
    let fs = server.open(keys, crate::transfer::net::system_clock());
    fs.write("/box/a", 0, b"x").await.unwrap();
    fs.finish("/box/a").await.unwrap();
    fs.copy_within("/box/a", "/box/b").await.unwrap();
    assert_eq!(fs.read("/box/b", 0, 10).await.unwrap(), b"x");
    assert_eq!(server.store.lock().unwrap().exchanges, 0);
}
