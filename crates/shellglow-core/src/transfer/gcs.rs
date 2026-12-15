// SPDX-License-Identifier: GPL-3.0-only
//! Google Cloud Storage as folders, through its XML interface, which is shaped like S3's (ADR 0061). The S3 code
//! does the work; this module signs in.
//!
//! With HMAC keys, requests are signed as S3 Signature Version 4. With a service account key, Shellglow signs a
//! token (RS256) with the key, exchanges it at Google for an access token, keeps that only in memory and gets a
//! new one shortly before it runs out. Signing in as a Google user is left for its own ADR: the ways of signing
//! in are a list, so it can be added as one more.

use super::http::{Endpoint, HttpClient, Request};
use super::net::{Clock, Dial, Tls};
use super::s3::{S3Config, S3Fs};
use super::web::{encode, split_url};
use crate::secret::Secret;
use crate::{Error, Result};
use base64::Engine;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

#[cfg(test)]
mod tests;

/// Google's address for the XML interface.
const GOOGLE: &str = "https://storage.googleapis.com";
const TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
/// Reading and writing objects, and making and removing buckets.
const SCOPE: &str = "https://www.googleapis.com/auth/devstorage.read_write";
/// How long an access token is asked for, and how long before its end a new one is fetched.
const LIFE: i64 = 3600;
const EARLY: i64 = 300;

/// How to sign in. A list, so that signing in as a Google user can be added later as one more way.
#[derive(Clone, Debug)]
pub enum GcsSignIn {
    /// An HMAC key pair made for the project or a service account.
    HmacKeys { access_key: String, secret: Secret },
    /// The JSON key file Google gives for a service account, all of it.
    ServiceAccount(Secret),
}

impl GcsSignIn {
    /// The words a host keeps for each way, in the order the host editor shows them.
    pub const CHOICES: [&'static str; 2] = ["hmac", "service_account"];

    /// The way named by a host's word, with its user name and secret. An empty word is HMAC keys.
    pub fn chosen(word: &str, user: &str, secret: Secret) -> Result<Self> {
        match word {
            "" | "hmac" => Ok(Self::HmacKeys { access_key: user.trim().to_string(), secret }),
            "service_account" => Ok(Self::ServiceAccount(secret)),
            other => Err(Error::Unsupported(crate::words::fill(
                "Shellglow can't sign in to Google with {} yet",
                &[other],
            ))),
        }
    }
}

/// Where the storage is and how to sign in.
#[derive(Clone, Debug)]
pub struct GcsConfig {
    pub sign_in: GcsSignIn,
    /// `None` is Google. Otherwise an emulator's address.
    pub endpoint: Option<String>,
    /// Show only this bucket, for keys that may not list them all.
    pub bucket: Option<String>,
    pub timeout: Duration,
}

impl GcsConfig {
    pub fn new(sign_in: GcsSignIn, endpoint: Option<&str>) -> Self {
        Self {
            sign_in,
            endpoint: endpoint.map(str::trim).filter(|e| !e.is_empty()).map(String::from),
            bucket: None,
            timeout: Duration::from_secs(60),
        }
    }
}

/// Opens Google Cloud Storage as a file system.
pub fn open(config: GcsConfig, dial: Dial, tls: Tls, clock: Clock) -> Result<S3Fs> {
    let endpoint = config.endpoint.as_deref().unwrap_or(GOOGLE);
    let (access_key, secret, bearer, project) = match config.sign_in {
        GcsSignIn::HmacKeys { access_key, secret } => (access_key, secret, None, None),
        GcsSignIn::ServiceAccount(json) => {
            let account = ServiceAccount::read(&json)?;
            let project = Some(account.project.clone()).filter(|p| !p.is_empty());
            let tokens = Tokens::new(account, dial.clone(), tls.clone(), clock.clone(), config.timeout)?;
            (String::new(), Secret::new(""), Some(Arc::new(tokens)), project)
        }
    };
    // Signed as S3 is, with the region Google takes for any.
    let mut s3 = S3Config::custom(endpoint, "auto", &access_key, secret);
    s3.google = true;
    s3.bearer = bearer;
    s3.project = project;
    s3.bucket = config.bucket;
    s3.timeout = config.timeout;
    S3Fs::new(s3, dial, tls, clock)
}

/// What Shellglow needs from a service account's key file.
pub(crate) struct ServiceAccount {
    email: String,
    key_id: String,
    /// The private key, as PKCS #8.
    key: Zeroizing<Vec<u8>>,
    token_uri: String,
    project: String,
}

#[derive(serde::Deserialize)]
struct KeyFile {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    client_email: String,
    #[serde(default)]
    private_key: String,
    #[serde(default)]
    private_key_id: String,
    #[serde(default)]
    token_uri: String,
    #[serde(default)]
    project_id: String,
}

impl ServiceAccount {
    pub(crate) fn read(json: &Secret) -> Result<Self> {
        let bad =
            || Error::Auth("that isn't a service account key: paste all of the JSON file Google gave".into());
        let mut file: KeyFile = serde_json::from_str(json.expose().trim()).map_err(|_| bad())?;
        let pem = Zeroizing::new(std::mem::take(&mut file.private_key));
        if file.kind != "service_account" || file.client_email.is_empty() {
            return Err(bad());
        }
        let body: Zeroizing<String> = Zeroizing::new(
            pem.lines().filter(|l| !l.starts_with("-----")).flat_map(|l| l.trim().chars()).collect(),
        );
        let key = Zeroizing::new(
            base64::engine::general_purpose::STANDARD.decode(body.as_bytes()).map_err(|_| bad())?,
        );
        // Checked now, so a key that can't sign is said when the place opens.
        ring::signature::RsaKeyPair::from_pkcs8(&key).map_err(|_| bad())?;
        let token_uri = if file.token_uri.is_empty() { TOKEN_URI.to_string() } else { file.token_uri };
        Ok(Self {
            email: file.client_email,
            key_id: file.private_key_id,
            key,
            token_uri,
            project: file.project_id,
        })
    }

    /// The signed token that asks Google for an access token (RFC 7523).
    pub(crate) fn assertion(&self, now: i64) -> Result<Zeroizing<String>> {
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let head = serde_json::json!({ "alg": "RS256", "typ": "JWT", "kid": self.key_id });
        let claims = serde_json::json!({
            "iss": self.email,
            "scope": SCOPE,
            "aud": self.token_uri,
            "iat": now,
            "exp": now + LIFE,
        });
        let text = format!("{}.{}", url.encode(head.to_string()), url.encode(claims.to_string()));
        let cant = || Error::Auth("the service account's key can't sign".into());
        let pair = ring::signature::RsaKeyPair::from_pkcs8(&self.key).map_err(|_| cant())?;
        let mut signature = vec![0; pair.public().modulus_len()];
        let rng = ring::rand::SystemRandom::new();
        pair.sign(&ring::signature::RSA_PKCS1_SHA256, &rng, text.as_bytes(), &mut signature)
            .map_err(|_| cant())?;
        Ok(Zeroizing::new(format!("{text}.{}", url.encode(signature))))
    }
}

/// Access tokens for a service account, fetched when needed and kept only in memory.
pub struct Tokens {
    account: ServiceAccount,
    http: HttpClient,
    endpoint: Endpoint,
    path: String,
    clock: Clock,
    /// The token and when it runs out.
    current: Mutex<Option<(Secret, i64)>>,
    /// Only one exchange at a time: the others wait for its token.
    fetching: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tokens([redacted])")
    }
}

/// Whether an address is this computer's, where a token may be fetched without encryption (an emulator).
fn local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

impl Tokens {
    pub(crate) fn new(
        account: ServiceAccount,
        dial: Dial,
        tls: Tls,
        clock: Clock,
        timeout: Duration,
    ) -> Result<Self> {
        let (endpoint, path) = split_url(&account.token_uri)?;
        // The key's proof goes there, and the token comes back.
        if !endpoint.https && !local(&endpoint.host) {
            return Err(Error::Invalid(crate::words::fill(
                "{} isn't encrypted, so a token can't be asked for there",
                &[&account.token_uri],
            )));
        }
        Ok(Self {
            account,
            http: HttpClient::new(dial, tls, timeout),
            endpoint,
            path: encode(&path, true),
            clock,
            current: Mutex::new(None),
            fetching: tokio::sync::Mutex::new(()),
        })
    }

    fn fresh(&self) -> Option<String> {
        let now = (self.clock)();
        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        current
            .as_ref()
            .filter(|(_, until)| now < until - EARLY)
            .map(|(t, _)| format!("Bearer {}", t.expose()))
    }

    /// The `Authorization` header's value, with a token that has time left.
    pub(crate) async fn header(&self) -> Result<String> {
        if let Some(h) = self.fresh() {
            return Ok(h);
        }
        let _one = self.fetching.lock().await;
        if let Some(h) = self.fresh() {
            return Ok(h);
        }
        let (token, life) = self.exchange().await?;
        let header = format!("Bearer {}", token.expose());
        let until = (self.clock)() + life;
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Some((token, until));
        Ok(header)
    }

    /// Forgets the token, after the server refused it.
    pub(crate) fn forget(&self) {
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    async fn exchange(&self) -> Result<(Secret, i64)> {
        let assertion = self.account.assertion((self.clock)())?;
        let mut body = Zeroizing::new(String::from(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=",
        ));
        body.push_str(&encode(&assertion, false));
        let headers = [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())];
        let target = if self.path.is_empty() { "/" } else { self.path.as_str() };
        let request = Request { method: "POST", target, headers: &headers, body: body.as_bytes() };
        let mut response = self.http.send(&self.endpoint, &request).await?;
        let mut answer = Zeroizing::new(response.body.all(64 * 1024).await?);
        let json: serde_json::Value = serde_json::from_slice(&answer).unwrap_or_default();
        answer.zeroize();
        if response.status >= 300 {
            let said = json.get("error_description").or_else(|| json.get("error")).and_then(|v| v.as_str());
            let status = response.status.to_string();
            return Err(Error::Auth(match said {
                Some(said) => crate::words::fill("Google refused the service account key: {}", &[said]),
                None => crate::words::fill("Google refused the service account key ({})", &[&status]),
            }));
        }
        let token = json.get("access_token").and_then(|v| v.as_str()).unwrap_or_default();
        if token.is_empty() {
            return Err(Error::Protocol("Google gave no access token".into()));
        }
        let life = json.get("expires_in").and_then(serde_json::Value::as_i64).unwrap_or(LIFE).clamp(60, LIFE);
        Ok((Secret::new(token), life))
    }
}
