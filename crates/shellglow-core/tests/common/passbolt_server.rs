// SPDX-License-Identifier: GPL-3.0-only
//! A stand-in Passbolt server, answering as the real one does: GPGAuth sign-in, sessions and their CSRF
//! token, resources of both kinds (v4 in the clear; v5 with details encrypted to the account's key or to a
//! shared key), secrets encrypted to the account's key, and the answer that asks for MFA. Shared by the
//! library's own tests and the engine's; whoever includes it brings `PassboltWeb`, `WebRequest`,
//! `WebAnswer`, `Secret`, `Error` and `Result` into scope.
#![allow(dead_code)]

use super::{Error, PassboltWeb, Result, Secret, WebAnswer, WebRequest};
use pgp::composed::{
    ArmorOptions, EncryptionCaps, KeyType, MessageBuilder, SecretKeyParamsBuilder, SignedPublicKey,
    SignedSecretKey, SubkeyParamsBuilder,
};
use pgp::crypto::{ecc_curve::ECCCurve, sym::SymmetricKeyAlgorithm};
use pgp::types::KeyDetails;
use serde_json::{Value, json};
use std::sync::{Mutex, OnceLock};

pub const ADDRESS: &str = "https://pass.example.com";
pub const USER: &str = "aaaaaaaa-1111-4222-8333-444444444444";
pub const PASSPHRASE: &str = "correct horse";
/// A login whose secret is JSON (password and description).
pub const V4: &str = "8b3e4f7a-1c2d-4e5f-9a0b-1c2d3e4f5a6b";
/// A login whose secret is the password alone.
pub const V4_PLAIN: &str = "11111111-2222-4333-8444-555555555555";
/// Details encrypted to the account's own key.
pub const V5_OWN: &str = "22222222-3333-4444-8555-666666666666";
/// Details encrypted to the organisation's shared key.
pub const V5_SHARED: &str = "33333333-4444-4555-8666-777777777777";
/// Details nobody can read.
pub const V5_BROKEN: &str = "44444444-5555-4666-8777-888888888888";
/// One the server refuses to a session that is still signed in.
pub const FORBIDDEN: &str = "77777777-8888-4999-8aaa-bbbbbbbbbbbb";
const SHARED_KEY: &str = "55555555-6666-4777-8888-999999999999";
const SOMEONE_ELSE: &str = "66666666-7777-4888-8999-aaaaaaaaaaaa";

pub struct Keys {
    /// The account's private key, as Passbolt's recovery kit holds it (locked with [`PASSPHRASE`]).
    pub armored: String,
    pub public: SignedPublicKey,
    fingerprint: String,
    /// The organisation's key for details, which has no passphrase.
    pub shared_armored: String,
    pub shared_public: SignedPublicKey,
}

fn generate(passphrase: Option<&str>) -> SignedSecretKey {
    let mut rng = rand::thread_rng();
    let sub = SubkeyParamsBuilder::default()
        .key_type(KeyType::ECDH(ECCCurve::Curve25519Legacy))
        .can_encrypt(EncryptionCaps::All)
        .passphrase(passphrase.map(str::to_string))
        .build()
        .unwrap();
    SecretKeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .can_sign(true)
        .primary_user_id("Joe <joe@example.com>".into())
        .passphrase(passphrase.map(str::to_string))
        .subkeys(vec![sub])
        .build()
        .unwrap()
        .generate(&mut rng)
        .unwrap()
}

/// Made once: making keys takes a moment.
pub fn keys() -> &'static Keys {
    static KEYS: OnceLock<Keys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let user = generate(Some(PASSPHRASE));
        let shared = generate(None);
        Keys {
            armored: user.to_armored_string(ArmorOptions::default()).unwrap(),
            public: user.to_public_key(),
            fingerprint: format!("{:X}", user.fingerprint()),
            shared_armored: shared.to_armored_string(ArmorOptions::default()).unwrap(),
            shared_public: shared.to_public_key(),
        }
    })
}

fn seal(to: &SignedPublicKey, text: &str) -> String {
    let mut rng = rand::thread_rng();
    let mut builder = MessageBuilder::from_bytes("", text.as_bytes().to_vec())
        .seipd_v1(&mut rng, SymmetricKeyAlgorithm::AES128);
    builder.encrypt_to_key(&mut rng, &to.public_subkeys[0]).unwrap();
    builder.to_armored_string(&mut rng, ArmorOptions::default()).unwrap()
}

/// As a query value: `+` for spaces, `%XX` for the rest that isn't plain.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b' ' => "+".to_string(),
            b if b.is_ascii_alphanumeric() || b"-_.".contains(&b) => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Default)]
struct State {
    token: Option<String>,
    sessions: Vec<String>,
    made: usize,
    asked: Vec<String>,
    cookies: Vec<String>,
    /// How large each answer was allowed to be, by request.
    most: Vec<(String, usize)>,
}

#[derive(Default)]
pub struct Server {
    state: Mutex<State>,
    /// The account asks for a second step when signing in.
    pub mfa: std::sync::atomic::AtomicBool,
    /// The organisation's keys can't be had.
    pub keys_broken: std::sync::atomic::AtomicBool,
}

fn answer(status: u16, headers: &[(&str, String)], body: Value) -> WebAnswer {
    WebAnswer {
        status,
        headers: headers.iter().map(|(n, v)| ((*n).to_string(), Secret::new(v.as_str()))).collect(),
        body: serde_json::to_vec(&body).unwrap().into(),
    }
}

fn success(body: Value) -> WebAnswer {
    answer(200, &[], json!({"header": {"status": "success", "code": 200, "message": "OK"}, "body": body}))
}

fn error(code: u16, message: &str, url: &str) -> WebAnswer {
    let header = json!({"status": "error", "code": code, "message": message, "url": url});
    answer(code, &[], json!({"header": header, "body": null}))
}

fn resources() -> Value {
    let k = keys();
    let own = json!({"object_type": "PASSBOLT_RESOURCE_METADATA", "name": "Database", "username": "dba",
        "uris": ["db.example.com"], "description": ""});
    let shared = json!({"object_type": "PASSBOLT_RESOURCE_METADATA", "name": "Shared box", "username": "ops",
        "uris": [], "description": "team"});
    json!([
        {"id": V4, "name": "Web server", "username": "joe", "uri": "ssh://web.example.com", "description": "",
         "resource_type_id": T1},
        {"id": V4_PLAIN, "name": "Router", "username": "admin", "uri": "", "description": "plain one",
         "resource_type_id": T2},
        {"id": V5_OWN, "metadata": seal(&k.public, &own.to_string()), "metadata_key_type": "user_key",
         "metadata_key_id": null, "resource_type_id": T3},
        {"id": V5_SHARED, "metadata": seal(&k.shared_public, &shared.to_string()),
         "metadata_key_type": "shared_key", "metadata_key_id": SHARED_KEY, "resource_type_id": T3},
        {"id": V5_BROKEN, "metadata": "not a message", "metadata_key_type": "user_key", "resource_type_id": T3},
        // Shared with keys the account has no copy of.
        {"id": "55555555-6666-4777-8888-999999999991", "metadata": seal(&k.shared_public, &shared.to_string()),
         "metadata_key_type": "shared_key", "metadata_key_id": "00000000-0000-4000-8000-0000000000a1",
         "resource_type_id": T3},
        {"id": "55555555-6666-4777-8888-999999999992", "metadata": seal(&k.shared_public, &shared.to_string()),
         "metadata_key_type": "shared_key", "metadata_key_id": "00000000-0000-4000-8000-0000000000a2",
         "resource_type_id": T3},
    ])
}

/// The kinds of resource, by id, as Passbolt names them.
const T1: &str = "11111111-aaaa-4aaa-8aaa-000000000001";
const T2: &str = "11111111-aaaa-4aaa-8aaa-000000000002";
const T3: &str = "11111111-aaaa-4aaa-8aaa-000000000003";

fn slug(kind: &str) -> Option<&'static str> {
    Some(match kind {
        T1 => "password-and-description",
        T2 => "password-string",
        T3 => "v5-default",
        _ => return None,
    })
}

fn secret_of(id: &str) -> Option<String> {
    Some(match id {
        V4 => json!({"password": "hun\"ter2", "description": "the old one"}).to_string(),
        V4_PLAIN => "s3cret pass".to_string(),
        V5_OWN => json!({"password": "db-pass", "description": "from secret"}).to_string(),
        V5_SHARED => json!({"password": "team-pass"}).to_string(),
        _ => return None,
    })
}

impl Server {
    /// Every request, as `METHOD target`.
    pub fn asked(&self) -> Vec<String> {
        self.state.lock().unwrap().asked.clone()
    }

    /// How large each answer was allowed to be, as `(target, bytes)`.
    #[allow(dead_code)]
    pub fn most(&self) -> Vec<(String, usize)> {
        self.state.lock().unwrap().most.clone()
    }

    /// Every `Cookie` header sent.
    pub fn cookies(&self) -> Vec<String> {
        self.state.lock().unwrap().cookies.clone()
    }

    /// Ends every session, as the server does after a while.
    pub fn expire(&self) {
        self.state.lock().unwrap().sessions.clear();
    }

    pub fn signed_in(&self) -> usize {
        self.state.lock().unwrap().sessions.len()
    }

    fn login(&self, st: &mut State, body: &[u8]) -> WebAnswer {
        let k = keys();
        let asked: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        let auth = &asked["gpg_auth"];
        if auth["keyid"].as_str() != Some(k.fingerprint.as_str()) {
            return error(404, "There is no user associated with this key.", "/auth/login.json");
        }
        let Some(given) = auth["user_token_result"].as_str() else {
            st.made += 1;
            let token = format!("gpgauthv1.3.0|36|00000000-0000-4000-8000-{:012}|gpgauthv1.3.0", st.made);
            let sealed = escape(&seal(&k.public, &token));
            st.token = Some(token);
            let failed =
                json!({"header": {"status": "error", "code": 200, "message": "The authentication failed."}});
            return answer(200, &[("x-gpgauth-user-auth-token", sealed)], failed);
        };
        if st.token.take().as_deref() != Some(given) {
            return error(403, "The authentication failed.", "/auth/login.json");
        }
        let session = format!("session-{}", st.made);
        st.sessions.push(session.clone());
        let cookies = [
            ("set-cookie", "theme=dark; path=/".to_string()),
            ("set-cookie", format!("passbolt_session={session}; path=/; secure; HttpOnly")),
        ];
        answer(200, &cookies, json!({"header": {"status": "success", "code": 200}, "body": null}))
    }
}

impl PassboltWeb for Server {
    fn send(&self, address: &str, r: &WebRequest<'_>) -> Result<WebAnswer> {
        let mut st = self.state.lock().unwrap();
        st.asked.push(format!("{} {}", if r.post { "POST" } else { "GET" }, r.target));
        st.most.push((r.target.to_string(), r.most));
        if address != ADDRESS {
            return Err(Error::Connect("nobody is there".into()));
        }
        let cookie = r.cookie.map(|c| c.expose().to_string()).unwrap_or_default();
        st.cookies.push(cookie.clone());
        let session = st
            .sessions
            .iter()
            .find(|s| cookie.split("; ").any(|c| c == format!("passbolt_session={s}")))
            .cloned();
        // Each session has its own token that guards against forged requests, sent back in a cookie and a
        // header: by every request but the first one after signing in, signing out included.
        let csrf = session.as_ref().map(|s| format!("csrf-{s}"));
        let csrf_ok = csrf.is_some()
            && r.csrf.map(|c| c.expose()) == csrf.as_deref()
            && csrf.as_ref().is_some_and(|t| cookie.split("; ").any(|c| c == format!("csrfToken={t}")));
        match (r.post, r.target) {
            (true, "/auth/login.json") => return Ok(self.login(&mut st, r.json)),
            (true, "/auth/logout.json") => {
                if let Some(s) = session.filter(|_| csrf_ok) {
                    st.sessions.retain(|kept| *kept != s);
                    return Ok(success(Value::Null));
                }
                return Ok(error(403, "Missing or incorrect CSRF cookie type.", r.target));
            }
            _ if session.is_none() => {
                return Ok(error(403, "Authentication is required to continue", r.target));
            }
            (false, "/users/me.json") => {
                // As Passbolt: the token comes with the answer, even when it asks for a second step.
                let set = [("set-cookie", format!("csrfToken={}; path=/; secure", csrf.unwrap_or_default()))];
                if self.mfa.load(std::sync::atomic::Ordering::SeqCst) {
                    let header = json!({"status": "error", "code": 403, "message": "MFA authentication is required.",
                        "url": "/mfa/verify/error.json"});
                    return Ok(answer(403, &set, json!({"header": header, "body": null})));
                }
                let me = json!({"header": {"status": "success", "code": 200},
                    "body": {"id": USER, "username": "joe@example.com"}});
                return Ok(answer(200, &set, me));
            }
            (false, "/auth/is-authenticated.json") => return Ok(success(Value::Null)),
            _ => {}
        }
        if !csrf_ok || r.post {
            return Ok(error(403, "Missing or incorrect CSRF cookie type.", r.target));
        }
        let all = resources();
        let rows = all.as_array().unwrap();
        let find = |id: &str| rows.iter().find(|row| row["id"] == id).cloned();
        let target = r.target;
        if target == "/resources.json" {
            return Ok(success(all.clone()));
        }
        if target == format!("/resources/{FORBIDDEN}.json") {
            return Ok(error(403, "You are not authorized to access that location.", target));
        }
        if target == "/metadata/keys.json?contain%5Bmetadata_private_keys%5D=1" {
            if self.keys_broken.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(error(500, "Internal error.", target));
            }
            let k = keys();
            let copy = json!({"object_type": "PASSBOLT_PRIVATE_KEY", "domain": ADDRESS,
                "armored_key": k.shared_armored, "passphrase": ""});
            return Ok(success(json!([{"id": SHARED_KEY, "armored_key": "public",
            "metadata_private_keys": [
                {"user_id": SOMEONE_ELSE, "data": "not for you"},
                {"user_id": USER, "data": seal(&k.public, &copy.to_string())},
            ]}])));
        }
        if let Some(id) = target.strip_prefix("/resources/").and_then(|t| t.strip_suffix(".json"))
            && let Some(row) = find(id)
        {
            return Ok(success(row));
        }
        if let Some(kind) = target.strip_prefix("/resource-types/").and_then(|t| t.strip_suffix(".json"))
            && let Some(slug) = slug(kind)
        {
            return Ok(success(json!({"id": kind, "slug": slug})));
        }
        if let Some(id) = target.strip_prefix("/secrets/resource/").and_then(|t| t.strip_suffix(".json"))
            && let Some(secret) = secret_of(id)
        {
            return Ok(success(json!({"id": "s", "resource_id": id, "data": seal(&keys().public, &secret)})));
        }
        Ok(error(404, "The resource does not exist.", target))
    }
}
