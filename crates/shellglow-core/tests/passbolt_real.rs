// SPDX-License-Identifier: GPL-3.0-only
//! Passbolt through the engine against a real Passbolt CE server (ADR 0023), not the stand-in: signing in with
//! GPGAuth, reading a v4 password, a v5 one whose details are encrypted to the account's key and one whose
//! details are encrypted to the organisation's shared key, listing them, and signing out.
//!
//! Skipped unless asked for: `SHELLGLOW_PASSBOLT_REAL` names an `account.json` made by
//! `scripts/passbolt-real/setup.js` against the container in `scripts/passbolt-real/compose.yml`, then
//! `cargo test -p shellglow-core --test passbolt_real -- --ignored`.
//!
//! The container serves plain HTTP on loopback, and the engine speaks only HTTPS: the transport here carries
//! each request over plain HTTP instead. Everything above the transport is the engine's own; the HTTPS client
//! is the app's, used and tested everywhere else.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::secrets::{
    CommandRunner, MemoryKeychain, Output, PassboltAccount, PassboltWeb, ProviderStatus, WebAnswer,
    WebRequest,
};
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use shellglow_core::{Error, Result};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

/// No program is run for Passbolt.
struct NoPrograms;
impl CommandRunner for NoPrograms {
    fn run(&self, program: &str, _: &[&str], _: &[(&str, &Secret)], _: Option<&Secret>) -> Result<Output> {
        panic!("{program} was run");
    }
}

/// One plain HTTP/1.0 exchange per request, to the container on loopback.
struct PlainWeb {
    server: String,
    asked: Mutex<Vec<String>>,
}

impl PassboltWeb for PlainWeb {
    fn send(&self, address: &str, request: &WebRequest<'_>) -> Result<WebAnswer> {
        let rest = address.strip_prefix("https://").expect("the engine asks over HTTPS");
        let path = rest.split_once('/').map(|(_, p)| p.trim_end_matches('/')).unwrap_or_default();
        let path = if path.is_empty() { String::new() } else { format!("/{path}") };
        let method = if request.post { "POST" } else { "GET" };
        self.asked.lock().unwrap().push(format!("{method} {}", request.target));
        let mut head = format!(
            "{method} {path}{} HTTP/1.0\r\nHost: {}\r\nAccept: application/json\r\n",
            request.target, self.server
        );
        if request.post {
            head.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                request.json.len()
            ));
        }
        if let Some(c) = request.cookie {
            head.push_str(&format!("Cookie: {}\r\n", c.expose()));
        }
        if let Some(c) = request.csrf {
            head.push_str(&format!("X-CSRF-Token: {}\r\n", c.expose()));
        }
        head.push_str("\r\n");
        let mut stream = TcpStream::connect(&self.server).map_err(Error::Io)?;
        stream.set_read_timeout(Some(Duration::from_secs(45))).map_err(Error::Io)?;
        stream.write_all(head.as_bytes()).map_err(Error::Io)?;
        stream.write_all(request.json).map_err(Error::Io)?;
        let mut all = Zeroizing::new(Vec::new());
        stream.read_to_end(&mut all).map_err(Error::Io)?;
        let split = all.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer with a head");
        let text = std::str::from_utf8(&all[..split]).unwrap();
        let mut lines = text.split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(n, v)| (n.trim().to_ascii_lowercase(), Secret::new(v.trim())))
            .collect();
        let body = Zeroizing::new(all[split + 4..].to_vec());
        if body.len() > request.most {
            return Err(Error::Protocol("the server's answer is too large".into()));
        }
        Ok(WebAnswer { status, headers, body })
    }
}

struct Account {
    address: String,
    server: String,
    key: String,
    passphrase: String,
    v4: String,
    v5own: String,
    v5shared: String,
}

fn account() -> Option<Account> {
    let path = std::env::var_os("SHELLGLOW_PASSBOLT_REAL")?;
    let text = std::fs::read_to_string(path).expect("the account file");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let s = |k: &str| v[k].as_str().unwrap().to_string();
    Some(Account {
        address: s("address"),
        server: s("plain").trim_start_matches("http://").to_string(),
        key: s("key"),
        passphrase: s("passphrase"),
        v4: s("v4"),
        v5own: s("v5own"),
        v5shared: s("v5shared"),
    })
}

fn core(web: Arc<PlainWeb>) -> Arc<Core> {
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(
            std::env::temp_dir().join("shellglow-vault-test").join(shellglow_core::model::new_id()),
        ),
        runner: Arc::new(NoPrograms),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: std::env::temp_dir().join("shellglow-passbolt-real-test"),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: Some(web),
        keepassxc: None,
        knock: None,
    })
    .unwrap();
    core.create_vault(&Secret::new("correct horse battery")).unwrap();
    core
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real Passbolt server: see the module's documentation"]
async fn a_real_passbolt_signs_in_and_gives_v4_and_v5_passwords() {
    let Some(acc) = account() else { panic!("SHELLGLOW_PASSBOLT_REAL names no account file") };
    let web = Arc::new(PlainWeb { server: acc.server.clone(), asked: Mutex::default() });
    let core = core(web.clone());

    // A wrong passphrase is refused, and nothing is kept.
    let wrong = PassboltAccount {
        address: acc.address.clone(),
        key: Secret::new(acc.key.as_str()),
        passphrase: Secret::new("not it"),
    };
    assert_eq!(core.passbolt_connect(&wrong, &|| false).unwrap(), ProviderStatus::Refused);
    // Found wrong before anything was sent.
    assert!(web.asked.lock().unwrap().is_empty());
    assert!(!core.manager_on("passbolt"));

    let account = PassboltAccount {
        address: acc.address.clone(),
        key: Secret::new(acc.key.as_str()),
        passphrase: Secret::new(acc.passphrase.as_str()),
    };
    assert_eq!(core.passbolt_connect(&account, &|| false).unwrap(), ProviderStatus::Ready);

    let read = |id: &str, field: &str| {
        let r = SecretRef::Passbolt(format!("passbolt://{id}/{field}"));
        core.secrets.get(&r).map(|s| s.expose().to_string())
    };
    // v4: details in the clear, the password (and a description) in the secret.
    assert_eq!(read(&acc.v4, "password").unwrap(), "v4 secret \"real\"");
    assert_eq!(read(&acc.v4, "username").unwrap(), "sg-user-v4");
    assert_eq!(read(&acc.v4, "uri").unwrap(), "https://v4.example.com");
    assert_eq!(read(&acc.v4, "name").unwrap(), "Shellglow v4");
    // v5, details encrypted to the account's own key.
    assert_eq!(read(&acc.v5own, "password").unwrap(), "v5 own secret");
    assert_eq!(read(&acc.v5own, "username").unwrap(), "sg-user-v5");
    assert_eq!(read(&acc.v5own, "uri").unwrap(), "https://v5.example.com");
    assert_eq!(read(&acc.v5own, "name").unwrap(), "Shellglow v5 own");
    // v5, details encrypted to the organisation's shared key, of which the account has a copy.
    assert_eq!(read(&acc.v5shared, "password").unwrap(), "v5 shared secret");
    assert_eq!(read(&acc.v5shared, "username").unwrap(), "sg-user-shared");
    assert_eq!(read(&acc.v5shared, "uri").unwrap(), "https://shared.example.com");
    // One that isn't there.
    assert!(read("00000000-0000-4000-8000-000000000000", "password").is_err());

    // Listed by name, all three.
    let names: Vec<String> = core.secrets.list("passbolt").unwrap().into_iter().map(|n| n.label).collect();
    for want in ["Shellglow v4", "Shellglow v5 own", "Shellglow v5 shared"] {
        assert!(names.iter().any(|n| n.contains(want)), "{want} in {names:?}");
    }

    // Locking the app signs the session out on the server.
    web.asked.lock().unwrap().clear();
    core.lock();
    let asked = web.asked.lock().unwrap().clone();
    assert!(asked.iter().any(|a| a == "POST /auth/logout.json"), "{asked:?}");
}
