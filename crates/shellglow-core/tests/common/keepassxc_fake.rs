// SPDX-License-Identifier: GPL-3.0-only
//! A stand-in KeePassXC, answering its browser protocol as KeePassXC does (ADR 0031): keys traded for each
//! conversation, every message encrypted with `crypto_box`, answers counted up from the nonce asked with, errors
//! by code, signals sent unasked, an association the person allows or not, and logins matched by address.
//! Shared by the library's own tests and the engine's; whoever includes it brings `KeePassXcConn`,
//! `KeePassXcLink`, `Error` and `Result` into scope.
#![allow(dead_code)]

use super::{Error, KeePassXcConn, KeePassXcLink, Result};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use crypto_box::aead::AeadInPlace;
use crypto_box::{PublicKey, SalsaBox, SecretKey};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

pub const UUID: &str = "0123456789abcdef0123456789abcdef";
pub const OTHER_UUID: &str = "fedcba9876543210fedcba9876543210";
pub const PASSWORD: &str = "kpxc-hunter2";
pub const NAME: &str = "shellglow-laptop";

/// One entry of the stand-in's database.
#[derive(Clone)]
pub struct Entry {
    pub url: String,
    pub uuid: String,
    pub name: String,
    pub login: String,
    pub password: String,
}

/// What the stand-in KeePassXC is like, and what it saw.
pub struct State {
    /// KeePassXC is open, with its browser integration on.
    pub open: bool,
    pub locked: bool,
    /// What the person answers in KeePassXC's association dialog; none: they haven't yet.
    pub approve: Option<bool>,
    /// The associations KeePassXC keeps: name and identification key.
    pub associations: Vec<(String, String)>,
    pub entries: Vec<Entry>,
    /// Answer with a nonce that isn't the one asked with, as an answer sent again would have.
    pub replay: bool,
    /// Say a database locked before every answer, as KeePassXC does unasked.
    pub signals: bool,
    /// How many conversations were opened.
    pub opened: usize,
    /// The actions asked, with whether a locked database was asked to be opened.
    pub asked: Vec<(String, bool)>,
    /// The addresses logins were asked for.
    pub urls: Vec<String>,
    /// Set the moment the person allows an association, as if the app locked just then.
    pub allowed_now: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// KeePassXC's own "Browser Access Request" for the logins asked: answered at once (true), refused
    /// (false), or waiting for the person (none).
    pub access: Option<bool>,
    /// Answer the key trade without the nonce counted up.
    pub keys_without_nonce: bool,
    /// How long each message KeePassXC says unasked takes to come.
    pub signal_delay: Duration,
    /// The action each wait was for, and how long it was allowed.
    pub waits: Vec<(String, Duration)>,
    /// How many waits were given up because Shellglow said stop.
    pub cancelled: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: true,
            locked: false,
            approve: Some(true),
            associations: Vec::new(),
            entries: vec![
                Entry {
                    url: "ssh://10.0.0.5".into(),
                    uuid: UUID.into(),
                    name: "Web server".into(),
                    login: "admin".into(),
                    password: PASSWORD.into(),
                },
                Entry {
                    url: "ssh://10.0.0.5:2222".into(),
                    uuid: OTHER_UUID.into(),
                    name: "Container".into(),
                    login: "root".into(),
                    password: "other-secret".into(),
                },
            ],
            replay: false,
            signals: false,
            opened: 0,
            asked: Vec::new(),
            urls: Vec::new(),
            allowed_now: None,
            access: Some(true),
            keys_without_nonce: false,
            signal_delay: Duration::ZERO,
            waits: Vec::new(),
            cancelled: 0,
        }
    }
}

#[derive(Clone, Default)]
pub struct Fake {
    pub state: Arc<Mutex<State>>,
}

impl Fake {
    pub fn with(f: impl FnOnce(&mut State)) -> Self {
        let fake = Self::default();
        f(&mut fake.state.lock().unwrap());
        fake
    }
    pub fn opened(&self) -> usize {
        self.state.lock().unwrap().opened
    }
}

impl KeePassXcLink for Fake {
    fn open(&self) -> Result<Box<dyn KeePassXcConn>> {
        let mut s = self.state.lock().unwrap();
        if !s.open {
            return Err(Error::NotFound("not open".into()));
        }
        s.opened += 1;
        Ok(Box::new(Conn {
            state: self.state.clone(),
            keys: None,
            out: VecDeque::new(),
            pending: false,
            action: String::new(),
        }))
    }
}

struct Conn {
    state: Arc<Mutex<State>>,
    /// KeePassXC's key for this conversation, and Shellglow's public one.
    keys: Option<(SecretKey, PublicKey)>,
    out: VecDeque<Vec<u8>>,
    /// An association, or an access request, waits for the person.
    pending: bool,
    /// The action last asked.
    action: String,
}

fn up(n: &[u8]) -> Vec<u8> {
    let mut out = n.to_vec();
    for b in &mut out {
        let (v, carry) = b.overflowing_add(1);
        *b = v;
        if !carry {
            break;
        }
    }
    out
}

impl Conn {
    fn error(&mut self, action: &str, code: &str) {
        let e = json!({"action": action, "errorCode": code, "error": "stand-in error"});
        self.out.push_back(e.to_string().into_bytes());
    }

    fn reply(&mut self, action: &str, nonce: &[u8], mut body: Value) {
        let s = self.state.lock().unwrap();
        let nonce = if s.replay { nonce.to_vec() } else { up(nonce) };
        let signals = s.signals;
        drop(s);
        body["nonce"] = json!(B64.encode(&nonce));
        body["success"] = json!("true");
        body["version"] = json!("2.7.9");
        let (host, client) = self.keys.as_ref().unwrap();
        let shared = SalsaBox::new(client, host);
        let mut sealed = body.to_string().into_bytes();
        let n: [u8; 24] = nonce.as_slice().try_into().unwrap();
        shared.encrypt_in_place(&crypto_box::Nonce::from(n), b"", &mut sealed).unwrap();
        if signals {
            self.out.push_back(br#"{"action":"database-locked"}"#.to_vec());
        }
        let answer = json!({"action": action, "message": B64.encode(&sealed), "nonce": B64.encode(&nonce)});
        self.out.push_back(answer.to_string().into_bytes());
    }

    fn known(&self, id: &str, key: &str) -> bool {
        self.state.lock().unwrap().associations.iter().any(|(i, k)| i == id && k == key)
    }
}

impl KeePassXcConn for Conn {
    fn send(&mut self, message: &[u8]) -> Result<()> {
        let outer: Value = serde_json::from_slice(message).unwrap();
        let action = outer["action"].as_str().unwrap().to_string();
        let unlock = outer["triggerUnlock"] == "true";
        self.state.lock().unwrap().asked.push((action.clone(), unlock));
        self.action.clone_from(&action);
        let nonce = B64.decode(outer["nonce"].as_str().unwrap()).unwrap();
        assert_eq!(nonce.len(), 24);
        assert_eq!(B64.decode(outer["clientID"].as_str().unwrap()).unwrap().len(), 24);
        if action == "change-public-keys" {
            let client = B64.decode(outer["publicKey"].as_str().unwrap()).unwrap();
            let client = PublicKey::from_slice(&client).unwrap();
            let mut b = [0u8; 32];
            getrandom::fill(&mut b).unwrap();
            let host = SecretKey::from(b);
            let public = B64.encode(host.public_key().as_bytes());
            self.keys = Some((host, client));
            let mut answer = json!({"action": action, "version": "2.7.9", "publicKey": public, "success": "true",
                "nonce": B64.encode(up(&nonce))});
            if self.state.lock().unwrap().keys_without_nonce {
                answer.as_object_mut().unwrap().remove("nonce");
            }
            self.out.push_back(answer.to_string().into_bytes());
            return Ok(());
        }
        let (host, client) = self.keys.as_ref().expect("keys are traded first");
        let shared = SalsaBox::new(client, host);
        let mut plain = B64.decode(outer["message"].as_str().unwrap()).unwrap();
        let n: [u8; 24] = nonce.as_slice().try_into().unwrap();
        shared
            .decrypt_in_place(&crypto_box::Nonce::from(n), b"", &mut plain)
            .expect("encrypted to KeePassXC");
        let inner: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(inner["action"], action.as_str());
        {
            let mut s = self.state.lock().unwrap();
            if s.locked {
                if unlock {
                    // The person unlocks it in KeePassXC's own dialog.
                    s.locked = false;
                } else {
                    drop(s);
                    self.error(&action, "1");
                    return Ok(());
                }
            }
        }
        match action.as_str() {
            "associate" => {
                let approve = self.state.lock().unwrap().approve;
                match approve {
                    Some(true) => {
                        let key = inner["idKey"].as_str().unwrap().to_string();
                        assert_eq!(inner["key"], B64.encode(self.keys.as_ref().unwrap().1.as_bytes()));
                        self.state.lock().unwrap().associations.push((NAME.into(), key));
                        self.reply(&action, &nonce, json!({"hash": "29234e", "id": NAME}));
                        if let Some(now) = &self.state.lock().unwrap().allowed_now {
                            now.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                    }
                    Some(false) => self.error(&action, "6"),
                    None => self.pending = true,
                }
            }
            "test-associate" => {
                if self.known(inner["id"].as_str().unwrap(), inner["key"].as_str().unwrap()) {
                    self.reply(&action, &nonce, json!({"hash": "29234e", "id": inner["id"]}));
                } else {
                    self.error(&action, "8");
                }
            }
            "get-logins" => {
                let keys = inner["keys"].as_array().unwrap();
                let ok =
                    keys.iter().any(|k| self.known(k["id"].as_str().unwrap(), k["key"].as_str().unwrap()));
                if !ok {
                    self.error(&action, "8");
                    return Ok(());
                }
                let url = inner["url"].as_str().unwrap().to_string();
                let found: Vec<Value> = {
                    let mut s = self.state.lock().unwrap();
                    s.urls.push(url.clone());
                    s.entries
                        .iter()
                        .filter(|e| e.url == url)
                        .map(|e| json!({"login": e.login, "name": e.name, "password": e.password, "uuid": e.uuid}))
                        .collect()
                };
                let access = self.state.lock().unwrap().access;
                if found.is_empty() {
                    self.error(&action, "15");
                } else if access.is_none() {
                    self.pending = true;
                } else if access == Some(false) {
                    self.error(&action, "6");
                } else {
                    self.reply(&action, &nonce, json!({"count": found.len().to_string(), "entries": found}));
                }
            }
            _ => self.error(&action, "12"),
        }
        Ok(())
    }

    fn receive(&mut self, wait: Duration, stop: &dyn Fn() -> bool) -> Result<Zeroizing<Vec<u8>>> {
        let started = std::time::Instant::now();
        let delay = {
            let mut s = self.state.lock().unwrap();
            s.waits.push((self.action.clone(), wait));
            s.signal_delay
        };
        loop {
            if let Some(m) = self.out.pop_front() {
                if m.starts_with(br#"{"action":"database-locked""#) {
                    std::thread::sleep(delay);
                }
                return Ok(Zeroizing::new(m));
            }
            if stop() {
                self.state.lock().unwrap().cancelled += 1;
                return Err(Error::Cancelled);
            }
            // Only the person's answer is waited for; anything else would have come at once.
            if !self.pending || started.elapsed() >= wait.min(Duration::from_secs(5)) {
                return Err(Error::Connect("no answer".into()));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
