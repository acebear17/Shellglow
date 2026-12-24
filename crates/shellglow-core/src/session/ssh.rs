// SPDX-License-Identifier: GPL-3.0-only
//! SSH: connecting (through proxies and other hosts), proving who we are, and opening channels.

use super::net::{self, AnyStream, Dialer};
use super::refused::Refused;
use super::{Answer, FromRemote, Known, KnownHosts, Link, Prompter, Question, ToRemote, link, x11};
use crate::secret::Secret;
use crate::tools::Cancel;
use crate::{Error, Result};
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::ssh_key::Algorithm;
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyBase64};
use russh::{Channel, ChannelMsg, ChannelOpenFailure, ChannelReadHalf, ChannelWriteHalf, cipher, kex, mac};
use std::borrow::Cow;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;

/// The most keys of the agent to offer one server.
const MAX_AGENT_KEYS: usize = 4;

/// A private key to try.
#[derive(Clone, Debug)]
pub struct KeyMaterial {
    pub label: String,
    /// The key's text (any format the engine reads), from the vault or a file.
    pub private: Secret,
    pub passphrase: Option<Secret>,
    /// An OpenSSH certificate to present with it.
    pub certificate: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Agent {
    #[default]
    Off,
    /// The system's agent (OpenSSH, or Pageant on Windows).
    System,
}

/// Everything needed to reach and sign in to one server.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<Secret>,
    pub keys: Vec<KeyMaterial>,
    pub key_warnings: Vec<String>,
    pub agent: Agent,
    pub proxy: Option<net::Proxy>,
    /// Servers to go through first, in order.
    pub jump: Vec<Target>,
    pub keepalive_secs: u32,
    pub compression: bool,
    pub legacy: bool,
    pub post_quantum: bool,
    pub agent_forwarding: bool,
    pub x11: bool,
    /// X11 programs get only what the X server's SECURITY extension allows them; without it, nothing is
    /// forwarded (ADR 0041).
    pub x11_untrusted: bool,
    /// How unknown keys are treated: ask, accept new ones, or refuse.
    pub host_keys: HostKeyPolicy,
    /// The algorithms the organisation allows (ADR 0004 M3); none means every one Shellglow offers.
    pub allowed: Allowed,
}

/// The algorithms that may be offered, by their SSH names. A list that is `None` doesn't narrow anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    pub kex: Option<Vec<String>>,
    pub ciphers: Option<Vec<String>>,
    pub host_keys: Option<Vec<String>>,
    pub macs: Option<Vec<String>>,
}

/// Names in a key exchange list that only say what the client supports; they aren't methods to allow.
fn marker(name: &str) -> bool {
    name.starts_with("ext-info-") || name.starts_with("kex-strict-")
}

/// Leaves out what isn't allowed; `None` allows all.
fn only<T: Clone>(list: &[T], allowed: Option<&Vec<String>>, name: impl Fn(&T) -> String) -> Vec<T> {
    list.iter().filter(|x| allowed.is_none_or(|a| a.iter().any(|n| *n == name(x)))).cloned().collect()
}

/// The setting each kind of algorithm is limited by, and what it is called in a sentence.
fn kind_words(kind: &russh::AlgorithmKind) -> (&'static str, &'static str) {
    match kind {
        russh::AlgorithmKind::Kex => ("key exchange method", "ssh.kex"),
        russh::AlgorithmKind::Key => ("host key type", "ssh.host_key_algorithms"),
        russh::AlgorithmKind::Cipher => ("cipher", "ssh.ciphers"),
        russh::AlgorithmKind::Mac => ("message check (MAC)", "ssh.macs"),
        russh::AlgorithmKind::Compression => ("compression method", "ssh.compression"),
    }
}

/// Algorithm names as a short list; the server's names are its own text, so only plain names are shown.
fn names(list: &[String]) -> String {
    let shown: Vec<&str> = list
        .iter()
        .map(String::as_str)
        .filter(|n| !marker(n) && n.len() <= 64 && n.bytes().all(|b| b.is_ascii_graphic()))
        .take(24)
        .collect();
    if shown.is_empty() { "none".into() } else { shown.join(", ") }
}

/// No algorithm of one kind in common: which list it was, what was allowed here and what the server offered.
fn no_common(kind: &russh::AlgorithmKind, ours: &[String], theirs: &[String]) -> String {
    let (what, key) = kind_words(kind);
    format!(
        "this computer and the server have no {what} in common (limited by the setting {key}). Allowed here: {}. The server offers: {}.",
        names(ours),
        names(theirs)
    )
}

/// Refuses before connecting when a limit left nothing of one kind to offer.
fn check_offer(p: &russh::Preferred) -> Result<()> {
    let empty = |kind: russh::AlgorithmKind| {
        let (what, key) = kind_words(&kind);
        Err(Error::Denied(format!(
            "no {what} is allowed: the setting {key} leaves none that Shellglow can use"
        )))
    };
    if p.kex.iter().all(|k| marker(k.as_ref())) {
        return empty(russh::AlgorithmKind::Kex);
    }
    if p.key.is_empty() {
        return empty(russh::AlgorithmKind::Key);
    }
    if p.cipher.is_empty() {
        return empty(russh::AlgorithmKind::Cipher);
    }
    if p.mac.is_empty() {
        return empty(russh::AlgorithmKind::Mac);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostKeyPolicy {
    #[default]
    Ask,
    AcceptNew,
    Strict,
}

/// The outside world, injected.
#[derive(Clone)]
pub struct Env {
    pub dialer: Arc<dyn Dialer>,
    pub known: Arc<dyn KnownHosts>,
    pub prompter: Arc<dyn Prompter>,
    pub x11: Arc<dyn x11::Local>,
}

/// The SHA-256 fingerprint of a base64 key body.
pub fn fingerprint_of(base64_key: &str) -> String {
    russh::keys::parse_public_key_base64(base64_key)
        .map_or_else(|_| "unknown".into(), |k| k.fingerprint(HashAlg::Sha256).to_string())
}

type Route = (String, u16);

/// The most channels a server may have open towards us at once (forwarded ports, the agent, X11
/// programs), so a server can't make us hold any number of connections and tasks.
const MAX_SERVER_CHANNELS: usize = 256;
/// How long an X11 program on the server has to show its cookie.
const X11_HELLO_TIME: Duration = Duration::from_secs(10);
/// How long the server has to open a connection onwards (`direct-tcpip`).
const DIRECT_TIME: Duration = Duration::from_secs(30);
/// How long a request the caller stopped waiting for is still listened to, to close what it opens. A server
/// that never answers mustn't keep the connection for ever.
const LATE_TIME: Duration = Duration::from_secs(5 * 60);
/// How long a goodbye may take to be queued: a server that has stopped reading mustn't hold whoever says it.
const CLOSE_TIME: Duration = Duration::from_secs(5);
/// The most output handed on at once. `russh` joins what waits in a channel, up to the whole window.
const PIECE: usize = 32 * 1024;

/// Places for channels the server opens; each is given back when its channel ends.
struct Slots(Arc<tokio::sync::Semaphore>);

impl Default for Slots {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::Semaphore::new(MAX_SERVER_CHANNELS)))
    }
}

impl Slots {
    fn take(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        self.0.clone().try_acquire_owned().ok()
    }
}

/// Why a server that offers a host certificate is refused: certificates aren't checked, and taking one as a plain
/// key would skip what makes it a certificate.
const HOST_CERTIFICATE_REFUSED: &str = "the server offered a host certificate, which isn't supported";

#[derive(Default)]
struct Shared {
    /// Channels the server has open towards us.
    slots: Slots,
    /// Ports forwarded from the server, and where each goes.
    routes: Mutex<HashMap<u32, (Route, watch::Receiver<bool>)>>,
    x11_cookie: Mutex<Option<String>>,
    /// X11 programs are shown to the X server with an untrusted cookie only.
    x11_untrusted: std::sync::atomic::AtomicBool,
    agent_ok: std::sync::atomic::AtomicBool,
    refused: Mutex<Option<String>>,
    /// The person was asked about the server's identity, which can take longer than a server waits.
    asked: std::sync::atomic::AtomicBool,
    /// The fingerprint of the server's host key.
    host_key: std::sync::OnceLock<String>,
    /// Requests for channels still waiting for the server's answer.
    pending_opens: std::sync::atomic::AtomicUsize,
    /// The transport, which `close` takes away when it can't ask for the connection to end.
    wire: Arc<Wire>,
    /// Told when the connection ends: its other end lives as long as the connection does.
    ended: Mutex<Option<tokio::sync::watch::Receiver<()>>>,
    /// Why the connection ended, once it has (see [`super::ended`]).
    gone: Mutex<Option<String>>,
}

struct Client {
    host: String,
    port: u16,
    policy: HostKeyPolicy,
    env: Env,
    shared: Arc<Shared>,
    /// A key the person accepted for this time, so connecting again doesn't ask twice.
    agreed: Arc<Mutex<Option<String>>>,
    /// Dropped with the connection, which tells [`Ssh::closed`].
    _alive: tokio::sync::watch::Sender<()>,
}

/// Errors from inside the protocol driver.
#[derive(Debug)]
pub struct Driver(String);
impl From<russh::Error> for Driver {
    fn from(e: russh::Error) -> Self {
        Driver(match &e {
            _ if crate::error::hung_up(&e) => crate::error::HUNG_UP.into(),
            russh::Error::KeepaliveTimeout | russh::Error::InactivityTimeout => {
                super::ended::TIMED_OUT.into()
            }
            russh::Error::NoCommonAlgo { kind, ours, theirs } => no_common(kind, ours, theirs),
            _ => e.to_string(),
        })
    }
}

impl client::Handler for Client {
    type Error = Driver;

    async fn disconnected(
        &mut self,
        reason: client::DisconnectReason<Driver>,
    ) -> std::result::Result<(), Driver> {
        let (why, result) = match reason {
            client::DisconnectReason::ReceivedDisconnect(info) => (server_said(&info.message), Ok(())),
            client::DisconnectReason::Error(e) => (gone_because(&e.0), Err(e)),
        };
        if let Ok(mut gone) = self.shared.gone.lock() {
            gone.get_or_insert(why);
        }
        result
    }

    async fn auth_banner(
        &mut self,
        banner: &str,
        _: &mut client::Session,
    ) -> std::result::Result<(), Driver> {
        // A banner is untrusted text: no control characters reach the screen, and nothing that turns
        // text around or hides it.
        let clean: String = super::shown(banner, true).chars().take(8192).collect();
        self.env.prompter.log(clean);
        Ok(())
    }

    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Driver> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            // Said plainly, not left as a bare failure to connect.
            if let Ok(mut r) = self.shared.refused.lock() {
                *r = Some(HOST_CERTIFICATE_REFUSED.into());
            }
            return Ok(false);
        };
        let algorithm = key.algorithm().to_string();
        let body = key.public_key_base64();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        // Of use only on a connection that is made, which means this key was accepted.
        let _ = self.shared.host_key.set(fingerprint.clone());
        let known = self.env.known.check(&self.host, self.port, &algorithm, &body);
        let previous = match known {
            Known::Yes => return Ok(true),
            Known::New => None,
            Known::Changed(old) => Some(old),
            // Not knowing is not the same as new.
            Known::Unreadable => {
                if let Ok(mut r) = self.shared.refused.lock() {
                    *r = Some("the list of known servers can't be read".into());
                }
                return Ok(false);
            }
        };
        if self.agreed.lock().is_ok_and(|a| a.as_deref() == Some(fingerprint.as_str())) {
            return Ok(true);
        }
        let refuse = |why: &str| {
            if let Ok(mut r) = self.shared.refused.lock() {
                *r = Some(format!("{why} ({fingerprint})"));
            }
        };
        let answer = match (self.policy, &previous) {
            (HostKeyPolicy::Strict, _) => Answer::Cancel,
            (HostKeyPolicy::AcceptNew, None) => {
                // Trusted without asking, so the log is the only place the person can check it later.
                self.env
                    .prompter
                    .log(format!("The server is new; trusting its {algorithm} key {fingerprint}"));
                Answer::Trust
            }
            _ => {
                let q = Question::HostKey {
                    host: super::host_name(&self.host, self.port),
                    algorithm: algorithm.clone(),
                    fingerprint: fingerprint.clone(),
                    previous: previous.clone(),
                };
                self.shared.asked.store(true, std::sync::atomic::Ordering::Relaxed);
                self.env.prompter.ask(q).await
            }
        };
        match answer {
            Answer::Trust => {
                if let Err(e) = self.env.known.remember(&self.host, self.port, &algorithm, &body) {
                    self.env.prompter.log(format!("the key could not be remembered: {e}"));
                }
                Ok(true)
            }
            Answer::Once => {
                if let Ok(mut a) = self.agreed.lock() {
                    *a = Some(fingerprint);
                }
                Ok(true)
            }
            _ => {
                refuse(if previous.is_some() { "its key has changed" } else { "its key is not known" });
                Ok(false)
            }
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<client::Msg>,
        _address: &str,
        port: u32,
        _from: &str,
        _from_port: u32,
        reply: client::ChannelOpenHandle,
        _: &mut client::Session,
    ) -> std::result::Result<(), Driver> {
        let route = self.shared.routes.lock().ok().and_then(|r| r.get(&port).cloned());
        let Some(((host, to), mut agreed)) = route else {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        let Some(slot) = self.shared.slots.take() else {
            reply.reject(ChannelOpenFailure::ResourceShortage).await;
            return Ok(());
        };
        let dialer = self.env.dialer.clone();
        tokio::spawn(async move {
            let _slot = slot;
            // Nothing goes on until the server has agreed to listen: another may still hold the port.
            let refused = agreed.wait_for(|yes| *yes).await.is_err();
            if refused {
                reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
                return;
            }
            match dialer.dial(&host, to).await {
                Ok(mut s) => {
                    reply.accept().await;
                    let mut c = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await;
                }
                Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
            }
        });
        Ok(())
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        channel: Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _: &mut client::Session,
    ) -> std::result::Result<(), Driver> {
        if !self.shared.agent_ok.load(std::sync::atomic::Ordering::Relaxed) {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        }
        let Some(slot) = self.shared.slots.take() else {
            reply.reject(ChannelOpenFailure::ResourceShortage).await;
            return Ok(());
        };
        tokio::spawn(async move {
            let _slot = slot;
            match agent_stream().await {
                Ok(mut s) => {
                    reply.accept().await;
                    let mut c = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await;
                }
                Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
            }
        });
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        channel: Channel<client::Msg>,
        _: &str,
        _: u32,
        reply: client::ChannelOpenHandle,
        _: &mut client::Session,
    ) -> std::result::Result<(), Driver> {
        let cookie = self.shared.x11_cookie.lock().ok().and_then(|c| c.clone());
        let Some(cookie) = cookie else {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        let Some(slot) = self.shared.slots.take() else {
            reply.reject(ChannelOpenFailure::ResourceShortage).await;
            return Ok(());
        };
        let env = self.env.clone();
        let untrusted = self.shared.x11_untrusted.load(std::sync::atomic::Ordering::SeqCst);
        tokio::spawn(async move {
            let _slot = slot;
            reply.accept().await;
            let mut c = channel.into_stream();
            // The program must show our cookie, and soon, before this computer's X server is touched.
            let Ok(Some(first)) = tokio::time::timeout(X11_HELLO_TIME, x11_hello(&mut c, &cookie)).await
            else {
                return;
            };
            let display = env.x11.display();
            let real = if untrusted {
                // Without an untrusted cookie the program is let go: never shown the person's own.
                match env.x11.untrusted_cookie(&display).await {
                    Ok(cookie) => Some(cookie),
                    Err(why) => {
                        // xauth makes no cookie either when the X server has gone, and then the programs already
                        // connected went with it: told as that, not as one program turned away.
                        let gone = matches!(why, x11::NoUntrusted::Failed(_))
                            && x11::connect(&display).await.is_err();
                        let why = if gone { x11::NoUntrusted::NoServer } else { why };
                        return env.prompter.x11_program_refused(why);
                    }
                }
            } else {
                // Reading a file: not on a thread that runs other tasks.
                let shown = display.clone();
                tokio::task::spawn_blocking(move || x11::real_cookie(&shown)).await.ok().flatten()
            };
            let Ok(Some(msg)) = x11::swap_cookie(&first, &cookie, real.as_ref().map(|r| r.as_slice())) else {
                return;
            };
            let Ok(mut s) = x11::connect(&display).await else {
                // Not retried with another cookie: the program is let go, and the person is told.
                if untrusted {
                    env.prompter.x11_program_refused(x11::NoUntrusted::NoServer);
                }
                return;
            };
            if s.write_all(&msg).await.is_ok() {
                let _ = tokio::io::copy_bidirectional(&mut c, &mut s).await;
            }
        });
        Ok(())
    }
}

/// Read an X11 program's first message, as far as its cookie. `None` when the cookie is wrong, the message
/// is not X11, it is too long, or the channel ends first.
async fn x11_hello(c: &mut (impl tokio::io::AsyncRead + Unpin), cookie: &str) -> Option<Vec<u8>> {
    let mut first = Vec::new();
    let mut buf = [0u8; 1024];
    while first.len() < 8192 {
        match c.read(&mut buf).await {
            Ok(n @ 1..) => first.extend_from_slice(buf.get(..n).unwrap_or_default()),
            _ => return None,
        }
        // Checked against no real cookie: only whether ours was shown.
        match x11::swap_cookie(&first, cookie, None) {
            Ok(None) => {}
            Ok(Some(_)) => return Some(first),
            Err(_) => return None,
        }
    }
    None
}

#[cfg(unix)]
async fn agent_stream() -> Result<AnyStream> {
    let path =
        std::env::var("SSH_AUTH_SOCK").map_err(|_| Error::NotFound("no SSH agent is running".into()))?;
    Ok(Box::new(tokio::net::UnixStream::connect(path).await?))
}
#[cfg(windows)]
async fn agent_stream() -> Result<AnyStream> {
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new()
        .open(r"\\.\pipe\openssh-ssh-agent")
        .map_err(|_| Error::NotFound("no SSH agent is running".into()))?;
    Ok(Box::new(pipe))
}

type AnyAgent = AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>;

async fn agent_client() -> Result<AnyAgent> {
    #[cfg(unix)]
    let a = AgentClient::connect_env().await.map(|a| a.dynamic());
    #[cfg(windows)]
    let a = match AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
        Ok(a) => Ok(a.dynamic()),
        Err(_) => AgentClient::connect_pageant().await.map(|a| a.dynamic()),
    };
    a.map_err(|_| Error::NotFound("no SSH agent is running".into()))
}

/// The algorithms to offer, within what the organisation allows.
pub fn offered(t: &Target, known: &[String]) -> russh::Preferred {
    let p = preferred(t.legacy, t.post_quantum, t.compression, known);
    let a = &t.allowed;
    russh::Preferred {
        kex: Cow::Owned(
            p.kex
                .iter()
                .copied()
                .filter(|k| {
                    marker(k.as_ref()) || a.kex.as_ref().is_none_or(|l| l.iter().any(|n| n == k.as_ref()))
                })
                .collect(),
        ),
        key: Cow::Owned(only(&p.key, a.host_keys.as_ref(), ToString::to_string)),
        cipher: Cow::Owned(only(&p.cipher, a.ciphers.as_ref(), |c| c.as_ref().to_string())),
        mac: Cow::Owned(only(&p.mac, a.macs.as_ref(), |m| m.as_ref().to_string())),
        ..p
    }
}

/// The algorithms to offer. Old, weak ones only when asked for.
pub fn preferred(legacy: bool, post_quantum: bool, compression: bool, known: &[String]) -> russh::Preferred {
    let base = russh::Preferred::DEFAULT;
    let mut kex_list: Vec<_> =
        base.kex.iter().copied().filter(|k| post_quantum || *k != kex::MLKEM768X25519_SHA256).collect();
    // russh leaves these out of its own list since 0.67, for what they cost a server. Some servers accept
    // nothing else that isn't SHA-1.
    for k in [kex::DH_G18_SHA512, kex::DH_G17_SHA512, kex::DH_G16_SHA512, kex::DH_G15_SHA512] {
        if !kex_list.contains(&k) {
            let at = kex_list.iter().position(|x| *x == kex::DH_G14_SHA256).unwrap_or(kex_list.len());
            kex_list.insert(at, k);
        }
    }
    let mut ciphers: Vec<_> = base.cipher.to_vec();
    let mut macs: Vec<_> = base.mac.to_vec();
    let mut keys: Vec<Algorithm> =
        base.key.iter().filter(|k| legacy || !matches!(k, Algorithm::Rsa { hash: None })).cloned().collect();
    if legacy {
        // Before the markers at the end of the list, so they are still real choices.
        for k in [kex::DH_GEX_SHA1, kex::DH_G14_SHA1, kex::DH_G1_SHA1] {
            if !kex_list.contains(&k) {
                let at =
                    kex_list.iter().position(|x| x.as_ref().contains("ext-info")).unwrap_or(kex_list.len());
                kex_list.insert(at, k);
            }
        }
        for c in [cipher::AES_256_CBC, cipher::AES_128_CBC] {
            if !ciphers.contains(&c) {
                ciphers.push(c);
            }
        }
        if !macs.contains(&mac::HMAC_SHA1) {
            macs.push(mac::HMAC_SHA1);
        }
    }
    // Ask first for a kind of key we already know, so a server with several doesn't look new.
    let family = |a: &Algorithm| match a {
        Algorithm::Rsa { .. } => "ssh-rsa".to_string(),
        other => other.to_string(),
    };
    keys.sort_by_key(|k| {
        !known.iter().any(|n| *n == family(k) || (n.contains("rsa") && family(k) == "ssh-rsa"))
    });
    // Only the kind that starts after signing in (zlib@openssh.com): before that, whoever answers could
    // feed the decompressor anything. Off means off.
    let comp = if compression {
        vec![russh::compression::ZLIB_LEGACY, russh::compression::NONE]
    } else {
        vec![russh::compression::NONE]
    };
    russh::Preferred {
        kex: Cow::Owned(kex_list),
        key: Cow::Owned(keys),
        cipher: Cow::Owned(ciphers),
        mac: Cow::Owned(macs),
        compression: Cow::Owned(comp),
        ..base
    }
}

/// A signed-in connection. Cheap to clone; channels share it.
#[derive(Clone)]
pub struct Ssh {
    handle: Arc<Handle<Client>>,
    shared: Arc<Shared>,
    env: Env,
    target: Arc<Target>,
    /// The name and password a person typed, and whether to keep them.
    typed: Option<(String, Secret, bool)>,
    /// Keeps the servers we go through connected.
    _via: Option<Arc<Ssh>>,
    /// Held by every copy that something uses, but not by the copies that only finish requests nobody waits for
    /// any more: when it is gone, nothing uses the connection.
    users: Arc<()>,
}

/// The result of running one command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub code: Option<u32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub truncated: bool,
}

/// How a command that could be stopped came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The server gave the exit status.
    Exited(u32),
    /// The server said a signal ended it.
    Signalled,
    /// The time limit passed before the server said it ended.
    TimedOut,
    /// The channel closed, or was given up on, without the server saying how the command ended.
    Unsaid,
}

/// What [`Ssh::exec_stoppable`] came back with.
#[derive(Clone, Debug)]
pub struct Ran {
    pub output: Output,
    pub ended: Ended,
    /// A stop was asked while the command ran.
    pub stopped: bool,
}

/// What to open on the server.
#[derive(Clone, Debug)]
pub struct ShellRequest {
    pub term: String,
    pub env: Vec<(String, String)>,
    pub command: Option<String>,
}

/// Connect and sign in.
pub async fn connect(target: &Target, env: &Env) -> Result<Ssh> {
    let mut via: Option<Arc<Ssh>> = None;
    for hop in &target.jump {
        let s = connect_one(hop, env, via.take()).await?;
        via = Some(Arc::new(s));
    }
    connect_one(target, env, via).await
}

/// How often the person may be asked who they are before giving up.
const MAX_ASKS: u32 = 6;
/// How many sets of questions a server may ask in all.
const MAX_ROUNDS: u32 = 12;

/// Who to sign in as, kept while connecting again.
struct Who {
    user: String,
    password: Option<Secret>,
    /// A password was tried already.
    tried: bool,
    asks: u32,
    /// The password that worked, when it was typed.
    used: Option<Secret>,
    /// The person wants it kept.
    save: bool,
}

impl Who {
    /// Ask for the name and password. False means: connect again, because the name changed (a server
    /// takes one name for each connection) or the server hung up meanwhile.
    async fn ask(&mut self, h: &Handle<Client>, t: &Target, env: &Env) -> Result<bool> {
        self.asks += 1;
        if self.asks > MAX_ASKS {
            return Err(Refused::password(&self.user, &t.host).into());
        }
        let before = self.user.clone();
        let q = Question::SignIn {
            host: t.host.clone(),
            port: if t.port == 0 { 22 } else { t.port },
            user: before.clone(),
            retry: self.tried,
        };
        let Answer::Text(v) = env.prompter.ask(q).await else { return Err(Error::Cancelled) };
        let mut v = v.into_iter();
        self.user = v.next().map(|s| s.expose().trim().to_string()).unwrap_or_default();
        self.password = v.next().filter(|p| !p.expose().is_empty());
        self.save = v.next().is_some_and(|s| s.expose() == "save");
        if self.user.is_empty() {
            return Err(Error::Cancelled);
        }
        let same = before.is_empty() || before == self.user;
        Ok(same && !h.is_closed())
    }
}

/// A target without anything secret.
fn bare(t: &Target) -> Target {
    Target {
        password: None,
        keys: Vec::new(),
        proxy: None,
        jump: t.jump.iter().map(bare).collect(),
        ..t.clone()
    }
}

async fn connect_one(t: &Target, env: &Env, via: Option<Arc<Ssh>>) -> Result<Ssh> {
    let mut who = Who {
        user: t.user.clone(),
        password: t.password.clone(),
        tried: false,
        asks: 0,
        used: None,
        save: false,
    };
    let agreed = Arc::new(Mutex::new(None));
    let mut slow = false;
    loop {
        let (mut handle, shared) = match reach(t, env, via.as_deref(), &agreed, &mut slow).await {
            Ok(x) => x,
            // Reading the question about the server took longer than it waits.
            Err(Error::Connect(e)) if slow && e == crate::error::HUNG_UP => {
                slow = false;
                continue;
            }
            Err(e) => return Err(e),
        };
        let signed_in = sign_in(&mut handle, t, env, &mut who).await.map_err(|e| match e {
            Error::Auth(_) if !t.key_warnings.is_empty() => {
                Error::Auth(format!("{}\n{}", crate::words::error(&e), t.key_warnings.join("\n")))
            }
            other => other,
        })?;
        if signed_in {
            env.prompter.log("Signed in".into());
            let typed = who.used.filter(|_| who.asks > 0).map(|p| (who.user.clone(), p, who.save));
            // Signed in: what it took isn't needed any more.
            let target = Target {
                user: who.user,
                password: None,
                keys: Vec::new(),
                jump: t.jump.iter().map(bare).collect(),
                ..t.clone()
            };
            let target = Arc::new(target);
            return Ok(Ssh {
                handle: Arc::new(handle),
                shared,
                env: env.clone(),
                target,
                typed,
                _via: via,
                users: Arc::new(()),
            });
        }
    }
}

async fn reach(
    t: &Target,
    env: &Env,
    via: Option<&Ssh>,
    agreed: &Arc<Mutex<Option<String>>>,
    slow: &mut bool,
) -> Result<(Handle<Client>, Arc<Shared>)> {
    let port = if t.port == 0 { 22 } else { t.port };
    let host = t.host.trim();
    if host.is_empty() {
        return Err(Error::Invalid("the host has no address".into()));
    }
    env.prompter.log(format!("Connecting to {host} port {port}"));
    let stream: AnyStream = match via {
        Some(v) => v.direct(host, port).await?,
        None => net::open(&*env.dialer, t.proxy.as_ref(), host, port, &t.user).await?,
    };
    let secs = u64::from(t.keepalive_secs);
    let preferred = offered(t, &env.known.algorithms(host, port));
    check_offer(&preferred)?;
    let mut config = client::Config::default();
    config.preferred = preferred;
    config.keepalive_interval = (secs > 0).then(|| Duration::from_secs(secs));
    config.keepalive_max = 3;
    config.inactivity_timeout = None;
    config.window_size = 4 << 20;
    config.nodelay = true;
    let shared = Arc::new(Shared::default());
    shared.agent_ok.store(t.agent_forwarding, std::sync::atomic::Ordering::Relaxed);
    let (alive, ended) = tokio::sync::watch::channel(());
    if let Ok(mut e) = shared.ended.lock() {
        *e = Some(ended);
    }
    let handler = Client {
        host: host.into(),
        port,
        policy: t.host_keys,
        env: env.clone(),
        shared: shared.clone(),
        agreed: agreed.clone(),
        _alive: alive,
    };
    let stream = shared.wire.carry(stream);
    let handle = client::connect_stream(Arc::new(config), stream, handler).await.map_err(|e| {
        *slow = shared.asked.load(std::sync::atomic::Ordering::Relaxed);
        match shared.refused.lock().ok().and_then(|mut r| r.take()) {
            Some(why) => Error::HostKey(why),
            None => Error::Connect(e.0),
        }
    })?;
    env.prompter.log("The server's identity is confirmed".into());
    Ok((handle, shared))
}

/// Sign in. False means: connect again with what the person typed.
async fn sign_in(h: &mut Handle<Client>, t: &Target, env: &Env, who: &mut Who) -> Result<bool> {
    if who.user.is_empty() && !who.ask(h, t, env).await? {
        return Ok(false);
    }
    let user = who.user.clone();
    who.used = None;
    let mut refused = Refused { host: t.host.clone(), user: user.clone(), ..Refused::default() };
    // Asking with nothing tells us what the server accepts (and shows its banner).
    let mut methods = match h.authenticate_none(&user).await? {
        AuthResult::Success => return Ok(true),
        AuthResult::Failure { remaining_methods, .. } => remaining_methods,
    };
    let allows = |m: &russh::MethodSet, k: russh::MethodKind| m.is_empty() || m.contains(&k);
    refused.allows_keys = allows(&methods, russh::MethodKind::PublicKey);
    let rsa = h.best_supported_rsa_hash().await.ok().flatten().flatten().or(Some(HashAlg::Sha512));

    // The host's own key first: it is the one the person chose.
    let mut mismatch = None;
    for k in &t.keys {
        if !allows(&methods, russh::MethodKind::PublicKey) {
            break;
        }
        env.prompter.log(format!("Trying the key {}", k.label));
        let Some(key) = unlock_key(k, env).await? else {
            refused.locked = true;
            continue;
        };
        let public = key.public_key().key_data().clone();
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa);
        let r = match &k.certificate {
            Some(c) => match russh::keys::Certificate::from_openssh(c) {
                Ok(c) if c.public_key() == &public => {
                    mismatch = None;
                    h.authenticate_openssh_cert(&user, key, c).await?
                }
                Ok(_) => {
                    mismatch = Some(&k.label);
                    continue;
                }
                Err(e) => return Err(Error::Invalid(format!("the certificate of {}: {e}", k.label))),
            },
            None => h.authenticate_publickey(&user, key).await?,
        };
        match r {
            AuthResult::Success => return Ok(true),
            AuthResult::Failure { remaining_methods, partial_success } => {
                methods = remaining_methods;
                refused.partly |= partial_success;
                refused.key |= !partial_success;
            }
        }
    }
    if let Some(label) = mismatch
        && !refused.key
        && !refused.partly
    {
        return Err(Error::Invalid(format!(
            "{label} · {}",
            crate::words::say("The certificate does not match the key.")
        )));
    }
    if t.agent != Agent::Off && allows(&methods, russh::MethodKind::PublicKey) {
        match agent_client().await {
            Ok(mut agent) => {
                // Servers hang up after about six tries, so leave room for the password.
                for id in
                    agent.request_identities().await.unwrap_or_default().into_iter().take(MAX_AGENT_KEYS)
                {
                    let r = match id {
                        AgentIdentity::PublicKey { key, comment } => {
                            env.prompter.log(format!("Trying the agent's key {comment}"));
                            let hash = if key.algorithm().is_rsa() { rsa } else { None };
                            h.authenticate_publickey_with(&user, key, hash, &mut agent).await
                        }
                        AgentIdentity::Certificate { certificate, comment } => {
                            env.prompter.log(format!("Trying the agent's certificate {comment}"));
                            h.authenticate_certificate_with(&user, certificate, rsa, &mut agent).await
                        }
                    };
                    match r {
                        Ok(AuthResult::Success) => return Ok(true),
                        Ok(AuthResult::Failure { remaining_methods, partial_success }) => {
                            methods = remaining_methods;
                            if partial_success {
                                refused.partly = true;
                                break;
                            }
                            refused.agent = true;
                        }
                        Err(e) => env.prompter.log(format!("The agent could not sign: {e}")),
                    }
                }
            }
            Err(e) => env.prompter.log(e.to_string()),
        }
    }
    refused.allows_passwords = allows(&methods, russh::MethodKind::Password)
        || allows(&methods, russh::MethodKind::KeyboardInteractive);
    if allows(&methods, russh::MethodKind::Password) {
        for _ in 0..3 {
            let p = match who.password.take() {
                Some(p) => p,
                None => {
                    if !who.ask(h, t, env).await? {
                        return Ok(false);
                    }
                    who.password.take().unwrap_or_else(|| Secret::new(""))
                }
            };
            who.tried = true;
            match h.authenticate_password(&user, p.expose()).await? {
                AuthResult::Success => {
                    who.used = Some(p);
                    return Ok(true);
                }
                AuthResult::Failure { remaining_methods, partial_success } => {
                    methods = remaining_methods;
                    refused.partly |= partial_success;
                    refused.password |= !partial_success;
                    if partial_success || !allows(&methods, russh::MethodKind::Password) {
                        break;
                    }
                }
            }
        }
    }
    if allows(&methods, russh::MethodKind::KeyboardInteractive) {
        let mut rounds = 0;
        for _ in 0..3 {
            let mut r = h.authenticate_keyboard_interactive_start(&user, None::<String>).await?;
            let mut answered = false;
            loop {
                match r {
                    KeyboardInteractiveAuthResponse::Success => return Ok(true),
                    KeyboardInteractiveAuthResponse::Failure { partial_success, .. } => {
                        // A password asked for as a question is still a password.
                        let password = who.used.take().is_some();
                        refused.partly |= partial_success;
                        refused.password |= password && !partial_success;
                        refused.questions |= answered && !password && !partial_success;
                        break;
                    }
                    KeyboardInteractiveAuthResponse::InfoRequest { name, instructions, prompts } => {
                        // A server could go on asking for ever.
                        rounds += 1;
                        if rounds > MAX_ROUNDS {
                            return Err(Error::Auth(format!("{} keeps asking", t.host)));
                        }
                        answered |= !prompts.is_empty();
                        let found = answer_prompts(h, t, env, who, (name, instructions), prompts).await?;
                        let Some(answers) = found else { return Ok(false) };
                        // The SSH library takes answers only as plain strings: `answers` is wiped when this
                        // round is over, but the plain copies handed over here are not, and stay in memory
                        // until it is reused.
                        let plain = answers.iter().map(|s| s.expose().to_string()).collect();
                        r = h.authenticate_keyboard_interactive_respond(plain).await?;
                    }
                }
            }
        }
    }
    Err(refused.into())
}

/// Answers to the server's questions; none means: connect again.
async fn answer_prompts(
    h: &Handle<Client>,
    t: &Target,
    env: &Env,
    who: &mut Who,
    (title, text): (String, String),
    prompts: Vec<client::Prompt>,
) -> Result<Option<Vec<Secret>>> {
    if prompts.is_empty() {
        return Ok(Some(Vec::new()));
    }
    // The server's words, shown as they are: nothing that turns text around or hides part of it.
    let prompts: Vec<(String, bool)> =
        prompts.into_iter().map(|p| (super::shown(&p.prompt, false), p.echo)).collect();
    let (title, text) = (super::shown(&title, false), super::shown(&text, true));
    // A single hidden "password" question is the same as being asked for the password.
    if let [(prompt, false)] = prompts.as_slice()
        && prompt.to_lowercase().contains("password")
        && !prompt.to_lowercase().contains("one")
    {
        if who.password.is_none() && !who.ask(h, t, env).await? {
            return Ok(None);
        }
        who.tried = true;
        let p = who.password.take().unwrap_or_else(|| Secret::new(""));
        // If this one is wrong, the next one takes its place.
        who.used = Some(p.clone());
        return Ok(Some(vec![p]));
    }
    let n = prompts.len();
    let q = Question::Interactive { title, text, prompts };
    match env.prompter.ask(q).await {
        Answer::Text(v) if v.len() == n => Ok(Some(v)),
        Answer::Text(_) => Err(Error::Invalid("an answer is missing".into())),
        _ => Err(Error::Cancelled),
    }
}

/// Whether a key failing to decode with a passphrase looks like the passphrase was wrong: decryption gave
/// garbage (bad padding, a check that doesn't match, a MAC that doesn't match), rather than the key being
/// unreadable or of a kind that isn't supported.
fn wrong_passphrase(e: &russh::keys::Error) -> bool {
    use russh::keys::{Error as E, ssh_key::Error as K};
    matches!(e, E::KeyIsCorrupt | E::Pad(_) | E::Unpad(_) | E::Pkcs8(_) | E::SshKey(K::Crypto | K::Ppk(_)))
}

async fn unlock_key(k: &KeyMaterial, env: &Env) -> Result<Option<PrivateKey>> {
    let mut pass = k.passphrase.clone();
    for retry in 0..3 {
        match russh::keys::decode_secret_key(k.private.expose(), pass.as_ref().map(Secret::expose)) {
            Ok(key) => return Ok(Some(key)),
            Err(russh::keys::Error::KeyIsEncrypted) => {}
            Err(e) if pass.is_none() => {
                return Err(Error::Invalid(format!("the key {} can't be read: {e}", k.label)));
            }
            // Asked again either way, but a key that fails for another reason says why in the log.
            Err(e) if !wrong_passphrase(&e) => {
                env.prompter.log(format!("The key {} can't be opened: {e}", k.label));
            }
            Err(_) => {}
        }
        match env.prompter.ask(Question::Passphrase { key: k.label.clone(), retry: retry > 0 }).await {
            Answer::Text(v) => pass = v.into_iter().next(),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

impl Ssh {
    pub fn typed(&self) -> Option<(String, Secret, bool)> {
        self.typed.clone()
    }
    pub fn target(&self) -> &Target {
        &self.target
    }
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    /// The SHA-256 fingerprint of the server's host key.
    pub fn host_key(&self) -> Option<&str> {
        self.shared.host_key.get().map(String::as_str)
    }

    /// Done once the connection has ended, however it ended.
    pub async fn closed(&self) {
        let ended = self.shared.ended.lock().ok().and_then(|e| e.clone());
        let Some(mut ended) = ended else { return };
        // Only ever an error: when the connection, which holds the other end, is gone.
        while ended.changed().await.is_ok() {}
    }

    /// Open a connection from the server to somewhere it can reach. The stream is a user of this connection
    /// like any copy of it: while it lives, a request the server never answers doesn't end the connection.
    pub async fn direct(&self, host: &str, port: u16) -> Result<AnyStream> {
        let io = self.direct_with_limit(host, port, DIRECT_TIME, LATE_TIME).await?.into_stream();
        Ok(Box::new(Holding { io, _keep: self.clone() }))
    }

    async fn direct_with_limit(
        &self,
        host: &str,
        port: u16,
        limit: Duration,
        late: Duration,
    ) -> Result<Channel<client::Msg>> {
        let through = &self.target.host;
        let receive = self.open_channel(Some((host.to_owned(), port)), late)?;
        // A server that never answers would otherwise hold the caller, and the forward's place, for ever.
        let mut pending = tokio::time::timeout(limit, receive)
            .await
            .map_err(|_| {
                Error::Connect(format!("{host} port {port} through {through}: the server didn't answer"))
            })?
            .map_err(|_| Error::Cancelled)?
            .map_err(|e| Error::Connect(format!("{host} port {port} through {through}: {e}")))?;
        pending.0.take().ok_or(Error::Cancelled)
    }

    /// Asks for a channel (to `to`, else a session) in a task of its own: russh must receive even a late
    /// reply, and the result owns cleanup until the caller accepts it. Refused while the server already owes
    /// answers to as many requests as one connection may have waiting.
    fn open_channel(
        &self,
        to: Option<(String, u16)>,
        late: Duration,
    ) -> Result<tokio::sync::oneshot::Receiver<std::result::Result<PendingChannel, russh::Error>>> {
        let waiting = PendingOpen::claim(&self.shared)
            .ok_or_else(|| Error::Connect(format!("{}{NOT_ANSWERING}", self.target.host)))?;
        let (send, receive) = tokio::sync::oneshot::channel();
        let users = Arc::downgrade(&self.users);
        // This copy is not a user: it only sees the request through.
        let ssh = Self { users: Arc::new(()), ..self.clone() };
        tokio::spawn(async move {
            let _waiting = waiting;
            let open = async {
                match to {
                    Some((host, port)) => {
                        ssh.handle.channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", 0).await
                    }
                    None => ssh.handle.channel_open_session().await,
                }
            };
            let used = || users.strong_count() > 0;
            let Some(result) = answer_or_end(open, late, used, ssh.end()).await else { return };
            let _ = send.send(result.map(|channel| PendingChannel(Some(channel), ssh.clone())));
        });
        Ok(receive)
    }

    /// A session channel; one confirmed after the caller gave up is closed.
    async fn session_channel(&self) -> Result<Channel<client::Msg>> {
        let mut pending = self.open_channel(None, LATE_TIME)?.await.map_err(|_| Error::Cancelled)??;
        pending.0.take().ok_or(Error::Cancelled)
    }

    /// Open a terminal (a login shell, or one command). `size`, its columns and rows, is read as the server is
    /// asked for it: opening the channel and finding an X server come first, and take their time.
    pub async fn shell(&self, req: &ShellRequest, size: impl Fn() -> (u16, u16) + Send) -> Result<Link> {
        let ch = self.session_channel().await?;
        let (mut r, w): (ChannelReadHalf, ChannelWriteHalf<client::Msg>) = ch.split();
        let guard = CloseOnDrop(Some(w), self.clone());
        let x11_asked = self.set_up(guard.writer()?, req, size).await?;
        let Some(w) = guard.keep() else { return Err(Error::Cancelled) };
        let (l, mut end) = link();
        let keep = self.clone();
        let shared = self.shared.clone();
        tokio::spawn(async move {
            while let Some(m) = end.rx.recv().await {
                let sent = match m {
                    ToRemote::Data(b) => w.data_bytes(b).await,
                    ToRemote::Resize { cols, rows } => {
                        w.window_change(u32::from(cols), u32::from(rows), 0, 0).await
                    }
                    ToRemote::Close => break,
                };
                if sent.is_err() {
                    break;
                }
            }
            let _ = w.eof().await;
            // Some servers only end a command when told to.
            let _ = w.signal(russh::Sig::KILL).await;
            let _ = w.close().await;
            drop(keep);
        });
        let prompter = self.env.prompter.clone();
        tokio::spawn(async move {
            let (mut code, mut signal, mut closed) = (None, None, false);
            // The X11 request is the only one of the terminal's set-up that asks for a reply, so the first one is
            // its answer.
            let mut x11_unanswered = x11_asked;
            while let Some(m) = r.wait().await {
                match m {
                    ChannelMsg::Success => x11_unanswered = false,
                    ChannelMsg::Failure if x11_unanswered => {
                        x11_unanswered = false;
                        prompter.x11_server_refused();
                    }
                    ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                        for piece in data.chunks(PIECE) {
                            if end.tx.send(FromRemote::Data(piece.to_vec())).await.is_err() {
                                return;
                            }
                        }
                    }
                    ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status as i32),
                    ChannelMsg::ExitSignal { signal_name, .. } => signal = Some(signal_text(&signal_name)),
                    ChannelMsg::Close => {
                        closed = true;
                        break;
                    }
                    _ => {}
                }
            }
            let reason = match (code, signal) {
                (Some(0), _) => super::ended::SIGNED_OUT.to_string(),
                (Some(n), _) => format!("{}{n}", super::ended::WITH_CODE),
                (None, Some(s)) => format!("{}{s}", super::ended::STOPPED),
                (None, None) => why_gone(&shared, closed).await,
            };
            let _ = end.tx.send(FromRemote::Closed { code, reason }).await;
        });
        Ok(l)
    }

    /// Everything a terminal needs before it starts. True when the server was asked to forward X11, and is to
    /// answer on the channel.
    async fn set_up(
        &self,
        ch: &ChannelWriteHalf<client::Msg>,
        req: &ShellRequest,
        size: impl Fn() -> (u16, u16) + Send,
    ) -> Result<bool> {
        let mut x11_asked = false;
        for (k, v) in &req.env {
            let _ = ch.set_env(false, k.as_str(), v.as_str()).await;
        }
        if self.target.agent_forwarding {
            let _ = ch.agent_forward(false).await;
        }
        if self.target.x11 {
            let display = self.env.x11.display();
            let untrusted = self.target.x11_untrusted;
            let there = x11::available(&display).await;
            // Whether an untrusted cookie can be made is found out before the server is offered anything.
            let refused = match (untrusted, there) {
                (false, _) => None,
                (true, false) => Some(x11::NoUntrusted::NoServer),
                (true, true) => self.env.x11.untrusted_cookie(&display).await.err(),
            };
            if let Some(why) = refused {
                self.env.prompter.x11_refused(why);
            } else if there {
                self.shared.x11_untrusted.store(untrusted, std::sync::atomic::Ordering::SeqCst);
                // One cookie per connection: the server's X11 channels don't say which shell they came from, so
                // a new cookie for each shell would lock out X programs started in the shells before it.
                let kept = self.shared.x11_cookie.lock().ok().and_then(|c| c.clone());
                let cookie = match kept {
                    Some(cookie) => cookie,
                    None => {
                        let fresh = x11::new_cookie()?;
                        let mut c =
                            self.shared.x11_cookie.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        c.get_or_insert(fresh).clone()
                    }
                };
                x11_asked =
                    ch.request_x11(true, false, x11::COOKIE, cookie.as_str(), u32::from(0u8)).await.is_ok();
            } else {
                self.env.prompter.log(
                    "This terminal has no X11 forwarding: no X server is running on this computer".into(),
                );
            }
        }
        let (cols, rows) = size();
        ch.request_pty(false, &req.term, u32::from(cols), u32::from(rows), 0, 0, &[]).await?;
        match &req.command {
            Some(c) => ch.exec(false, c.as_bytes()).await?,
            None => ch.request_shell(false).await?,
        }
        Ok(x11_asked)
    }

    /// Run one command and collect what it prints, up to `limit` bytes.
    pub async fn exec(
        &self,
        command: &str,
        stdin: Option<&[u8]>,
        limit: usize,
        timeout: Duration,
    ) -> Result<Output> {
        self.exec_watched(command, stdin, limit, timeout, &|_, _| {}).await
    }

    /// [`Ssh::exec`], and `watch` is given every piece the command prints as it arrives (true: on its error
    /// output), also what is past `limit` and so not collected. The command runs once, the same way.
    pub async fn exec_watched(
        &self,
        command: &str,
        stdin: Option<&[u8]>,
        limit: usize,
        timeout: Duration,
        watch: &(dyn Fn(bool, &[u8]) + Send + Sync),
    ) -> Result<Output> {
        let work = async {
            let (mut r, w) = self.session_channel().await?.split();
            // However this ends, the command is told to end too.
            let guard = CloseOnDrop(Some(w), self.clone());
            guard.writer()?.exec(true, command).await?;
            if let Some(b) = stdin {
                guard.writer()?.data_bytes(b.to_vec()).await?;
            }
            guard.writer()?.eof().await?;
            let mut out = Output::default();
            while let Some(m) = r.wait().await {
                match m {
                    ChannelMsg::Data { data } => {
                        data.chunks(PIECE).for_each(|piece| watch(false, piece));
                        keep(&mut out.stdout, &data, limit, &mut out.truncated);
                    }
                    ChannelMsg::ExtendedData { data, .. } => {
                        data.chunks(PIECE).for_each(|piece| watch(true, piece));
                        keep(&mut out.stderr, &data, limit, &mut out.truncated);
                    }
                    ChannelMsg::ExitStatus { exit_status } => out.code = Some(exit_status),
                    ChannelMsg::Failure => {
                        return Err(Error::Denied("the server refused to run the command".into()));
                    }
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            Ok(out)
        };
        tokio::time::timeout(timeout, work)
            .await
            .map_err(|_| Error::Connect("the command took too long".into()))?
    }

    /// [`Ssh::exec`] for a command a person can stop, telling apart how it ended and keeping what it had
    /// printed. `stop` before the command is sent: [`Error::Cancelled`], and nothing ran. After that the server
    /// is asked to end it (the SSH `signal` request, TERM) and is waited for `grace` to say that it did; then the
    /// channel is closed. A server that doesn't say so may still be running it.
    pub async fn exec_stoppable(
        &self,
        command: &str,
        limit: usize,
        timeout: Duration,
        grace: Duration,
        stop: &Cancel,
    ) -> Result<Ran> {
        let over = tokio::time::sleep(timeout);
        tokio::pin!(over);
        let channel = tokio::select! {
            biased;
            () = stop.cancelled() => return Err(Error::Cancelled),
            () = &mut over => return Err(Error::Connect("the command took too long".into())),
            opened = self.session_channel() => opened?,
        };
        let (mut r, w) = channel.split();
        // However this ends, the channel is closed.
        let guard = CloseOnDrop(Some(w), self.clone());
        stop.check()?;
        guard.writer()?.exec(true, command).await?;
        guard.writer()?.eof().await?;
        let mut output = Output::default();
        let (mut stopped, mut signalled, mut timed_out) = (false, false, false);
        let given_up = tokio::time::sleep(grace);
        tokio::pin!(given_up);
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled(), if !stopped => {
                    stopped = true;
                    // A server that doesn't take signals ignores this: its silence is told apart below.
                    let _ = guard.writer()?.signal(russh::Sig::TERM).await;
                    given_up.as_mut().reset(tokio::time::Instant::now() + grace);
                }
                () = &mut given_up, if stopped => break,
                () = &mut over => {
                    timed_out = true;
                    break;
                }
                message = r.wait() => match message {
                    Some(ChannelMsg::Data { data }) => {
                        keep(&mut output.stdout, &data, limit, &mut output.truncated);
                    }
                    Some(ChannelMsg::ExtendedData { data, .. }) => {
                        keep(&mut output.stderr, &data, limit, &mut output.truncated);
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => output.code = Some(exit_status),
                    Some(ChannelMsg::ExitSignal { .. }) => signalled = true,
                    Some(ChannelMsg::Failure) => {
                        return Err(Error::Denied("the server refused to run the command".into()));
                    }
                    Some(ChannelMsg::Close) | None => break,
                    Some(_) => {}
                },
            }
        }
        let ended = match output.code {
            Some(code) => Ended::Exited(code),
            None if signalled => Ended::Signalled,
            None if timed_out => Ended::TimedOut,
            None => Ended::Unsaid,
        };
        Ok(Ran { output, ended, stopped })
    }

    /// Open a subsystem as a plain stream (SFTP uses this).
    pub async fn subsystem(&self, name: &str) -> Result<AnyStream> {
        let mut ch = self.session_channel().await?;
        ch.request_subsystem(true, name).await?;
        loop {
            match ch.wait().await {
                Some(ChannelMsg::Success) => break,
                Some(ChannelMsg::Failure | ChannelMsg::Close) | None => {
                    let _ = ch.close().await;
                    return Err(Error::Unsupported(format!("the server has no {name}")));
                }
                _ => {}
            }
        }
        Ok(Box::new(Holding { io: ch.into_stream(), _keep: self.clone() }))
    }

    /// Keep `to` as where the server's connections to `port` go, unless another forward has the port.
    /// Connections wait there until the claim is told the server agreed; dropped untold, they are refused.
    fn claim(&self, port: u32, to: Route) -> Option<watch::Sender<bool>> {
        let mut routes = self.shared.routes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match routes.entry(port) {
            std::collections::hash_map::Entry::Occupied(_) => None,
            std::collections::hash_map::Entry::Vacant(free) => {
                let (agreed, wait) = watch::channel(false);
                free.insert((to, wait));
                Some(agreed)
            }
        }
    }

    /// Ask the server to listen. Returns the port it chose.
    pub async fn listen(&self, bind: &str, port: u16, to: Route) -> Result<u16> {
        let (send, receive) = tokio::sync::oneshot::channel();
        let (ssh, bind) = (self.clone(), bind.to_owned());
        tokio::spawn(async move {
            let result = ssh.listen_inner(&bind, port, to).await.map(|(port, agreed)| PendingListener {
                ssh: ssh.clone(),
                bind,
                port: Some(port),
                agreed,
            });
            let _ = send.send(result);
        });
        let mut pending = receive.await.map_err(|_| Error::Cancelled)??;
        let port = pending.port.take().ok_or(Error::Cancelled)?;
        // Only now that someone has the forward may its connections go on.
        pending.agreed.send_replace(true);
        Ok(port)
    }

    /// Ask the server to listen, giving the port it answers with. One silent for `late` has its connection
    /// ended: it may be listening already, and nothing else would undo that.
    async fn ask_to_listen(&self, bind: &str, port: u32, late: Duration) -> Option<u32> {
        match tokio::time::timeout(late, self.handle.tcpip_forward(bind, port)).await {
            Ok(answer) => answer.ok(),
            Err(_) => {
                self.close().await;
                None
            }
        }
    }

    async fn listen_inner(&self, bind: &str, port: u16, to: Route) -> Result<(u16, watch::Sender<bool>)> {
        let routes = || self.shared.routes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let refused = || Error::Denied(format!("the server won't listen on port {port}"));
        if port != 0 {
            // The route is in place before the server listens, so a connection that arrives at once finds it.
            let Some(agreed) = self.claim(u32::from(port), to) else {
                return Err(Error::Denied(format!("port {port} is already forwarded")));
            };
            if self.ask_to_listen(bind, u32::from(port), LATE_TIME).await.is_none() {
                routes().remove(&u32::from(port));
                return Err(refused());
            }
            return Ok((port, agreed));
        }
        let got = self.ask_to_listen(bind, 0, LATE_TIME).await.ok_or_else(refused)?;
        // The server chose it, so it isn't believed blindly: it must be a port, and not another forward's.
        let kept = match u16::try_from(got).ok().filter(|p| *p != 0) {
            None => Err(Error::Protocol("the server answered with no real port".into())),
            Some(chosen) => match self.claim(got, to) {
                Some(agreed) => Ok((chosen, agreed)),
                None => Err(Error::Denied(format!("port {chosen} is already forwarded"))),
            },
        };
        if kept.is_err() {
            // Don't leave the server listening for a forward that isn't kept.
            let cancel = self.handle.cancel_tcpip_forward(bind, got);
            let _ = tokio::time::timeout(LATE_TIME, cancel).await;
        }
        kept
    }
    pub async fn unlisten(&self, bind: &str, port: u16) -> Result<()> {
        if let Ok(mut r) = self.shared.routes.lock() {
            r.remove(&u32::from(port));
        }
        Ok(self.handle.cancel_tcpip_forward(bind, u32::from(port)).await?)
    }
    pub async fn close(&self) {
        let goodbye = self.handle.disconnect(russh::Disconnect::ByApplication, "", "");
        // Not even queued: the connection is stuck, so its transport is taken from under it.
        if tokio::time::timeout(CLOSE_TIME, goodbye).await.is_err() {
            self.shared.wire.cut();
        }
    }

    /// Ends the connection and waits until it is gone. Asking is not enough: a connection that was asked
    /// and goes on is cut off from its transport.
    async fn end(&self) {
        self.close().await;
        if tokio::time::timeout(CLOSE_TIME, self.closed()).await.is_err() {
            self.shared.wire.cut();
            let _ = tokio::time::timeout(CLOSE_TIME, self.closed()).await;
        }
    }
}

/// How [`Error::Connect`] ends, after the host, when the server already owes answers to as many requests as
/// one connection may have waiting. The words are found by this, to be said in the person's language.
pub const NOT_ANSWERING: &str = ": the server isn't answering";

/// Waits for the server's answer to a request, however late it comes; `None` when the connection was ended
/// instead. Whoever asked shares the connection with terminals, commands, files and forwards, so a server
/// silent for `late` ends it only once nothing is `used` of it any more. russh keeps a channel confirmed after
/// its request was dropped, with nothing left that could close it, so the request is never dropped while the
/// connection goes on: it is listened to until `end` is done and the connection gone, not only until it was
/// asked to go. An answer that comes while it is being ended doesn't stop that, or a connection whose goodbye
/// can't be sent would stay as it is; the answer is kept, with the channel it may bring, until the end.
async fn answer_or_end<T>(
    open: impl Future<Output = T>,
    late: Duration,
    used: impl Fn() -> bool,
    end: impl Future<Output = ()>,
) -> Option<T> {
    tokio::pin!(open);
    loop {
        match tokio::time::timeout(late, &mut open).await {
            Ok(answer) => return Some(answer),
            Err(_) if used() => {}
            Err(_) => break,
        }
    }
    tokio::pin!(end);
    let _answer = tokio::select! {
        biased;
        answer = &mut open => answer,
        () = &mut end => return None,
    };
    end.await;
    None
}

/// The most requests for channels one connection may have waiting for the server's answer. A server that
/// keeps the connection but leaves requests unanswered is not asked without end: each one waiting is a task
/// kept until the answer comes or the connection ends.
const MAX_PENDING_OPENS: usize = 64;

/// A request for a channel that is waiting for its answer.
struct PendingOpen(Arc<Shared>);
impl PendingOpen {
    /// `None` when as many as may wait are waiting already.
    fn claim(shared: &Arc<Shared>) -> Option<Self> {
        use std::sync::atomic::Ordering::SeqCst;
        let mut waiting = shared.pending_opens.load(SeqCst);
        while waiting < MAX_PENDING_OPENS {
            match shared.pending_opens.compare_exchange(waiting, waiting + 1, SeqCst, SeqCst) {
                Ok(_) => return Some(Self(shared.clone())),
                Err(now) => waiting = now,
            }
        }
        None
    }
}
impl Drop for PendingOpen {
    fn drop(&mut self) {
        self.0.pending_opens.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The transport under a connection, held where it can be taken from the protocol driver.
#[derive(Default)]
struct Wire(Mutex<WireState>);

#[derive(Default)]
struct WireState {
    stream: Option<AnyStream>,
    reading: Option<Waker>,
    writing: Option<Waker>,
}

impl Wire {
    fn state(&self) -> std::sync::MutexGuard<'_, WireState> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The stream to give the driver, which goes through here.
    fn carry(self: &Arc<Self>, stream: AnyStream) -> Wired {
        self.state().stream = Some(stream);
        Wired(self.clone())
    }

    /// Lets the transport go and wakes whoever waits on it, who finds it gone.
    fn cut(&self) {
        let (stream, reading, writing) = {
            let mut s = self.state();
            (s.stream.take(), s.reading.take(), s.writing.take())
        };
        drop(stream);
        for waker in [reading, writing].into_iter().flatten() {
            waker.wake();
        }
    }
}

/// The driver's end of a [`Wire`]; the transport goes when the driver drops it.
struct Wired(Arc<Wire>);

impl Wired {
    fn poll<T>(
        &self,
        cx: &mut Context<'_>,
        writes: bool,
        with: impl FnOnce(Pin<&mut AnyStream>, &mut Context<'_>) -> Poll<std::io::Result<T>>,
    ) -> Poll<std::io::Result<T>> {
        let mut state = self.0.state();
        let Some(stream) = state.stream.as_mut() else {
            return Poll::Ready(Err(std::io::ErrorKind::ConnectionAborted.into()));
        };
        let done = with(Pin::new(stream), cx);
        if done.is_pending() {
            let waiting = if writes { &mut state.writing } else { &mut state.reading };
            *waiting = Some(cx.waker().clone());
        }
        done
    }
}

impl Drop for Wired {
    fn drop(&mut self) {
        self.0.cut();
    }
}

impl tokio::io::AsyncRead for Wired {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        self.poll(cx, false, |s, cx| s.poll_read(cx, buf))
    }
}

impl tokio::io::AsyncWrite for Wired {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, b: &[u8]) -> Poll<std::io::Result<usize>> {
        self.poll(cx, true, |s, cx| s.poll_write(cx, b))
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.poll(cx, true, |s, cx| s.poll_flush(cx))
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.poll(cx, true, |s, cx| s.poll_shutdown(cx))
    }
}

/// Why a session closed without saying how its shell ended: the connection's reason once it is known (it can
/// come a moment after the session's own end), else the server closed only this session, or it was lost.
async fn why_gone(shared: &Shared, closed: bool) -> String {
    for _ in 0..10 {
        if let Some(why) = shared.gone.lock().ok().and_then(|g| g.clone()) {
            return why;
        }
        if closed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    if closed { super::ended::SESSION_CLOSED } else { super::ended::LOST }.to_string()
}

/// What the server said as it ended the connection, made safe to show and kept short.
fn server_said(message: &str) -> String {
    let said: String = super::shown(message, false).chars().take(200).collect();
    let said = said.trim();
    if said.is_empty() {
        super::ended::SERVER_CLOSED.into()
    } else {
        format!("{}{said}", super::ended::SERVER_SAID)
    }
}

/// Why the connection went away, from the error that ended it.
fn gone_because(error: &str) -> String {
    if error == super::ended::TIMED_OUT { super::ended::TIMED_OUT } else { super::ended::LOST }.to_string()
}

/// A signal's name as servers send it (TERM, KILL, HUP...).
fn signal_text(signal: &russh::Sig) -> String {
    let name = match signal {
        russh::Sig::ABRT => "ABRT",
        russh::Sig::ALRM => "ALRM",
        russh::Sig::FPE => "FPE",
        russh::Sig::HUP => "HUP",
        russh::Sig::ILL => "ILL",
        russh::Sig::INT => "INT",
        russh::Sig::KILL => "KILL",
        russh::Sig::PIPE => "PIPE",
        russh::Sig::QUIT => "QUIT",
        russh::Sig::SEGV => "SEGV",
        russh::Sig::TERM => "TERM",
        russh::Sig::USR1 => "USR1",
        russh::Sig::Custom(c) => return super::shown(c, false).chars().take(32).collect(),
    };
    name.into()
}

fn keep(to: &mut Vec<u8>, data: &[u8], limit: usize, truncated: &mut bool) {
    let room = limit.saturating_sub(to.len());
    // What a server printed may hold a secret: no copy is left behind as it grows.
    crate::wiped::extend(to, data.get(..room.min(data.len())).unwrap_or_default());
    *truncated |= data.len() > room;
}

/// Closes a channel that is given up half way, so nothing is left running on the server.
struct CloseOnDrop(Option<ChannelWriteHalf<client::Msg>>, Ssh);

struct PendingChannel(Option<Channel<client::Msg>>, Ssh);
impl Drop for PendingChannel {
    fn drop(&mut self) {
        let (Some(channel), Ok(rt)) = (self.0.take(), tokio::runtime::Handle::try_current()) else { return };
        let keep = self.1.clone();
        rt.spawn(async move {
            let _ = channel.close().await;
            drop(keep);
        });
    }
}

struct PendingListener {
    ssh: Ssh,
    bind: String,
    port: Option<u16>,
    /// Dropped unsaid, it refuses what is waiting on the forward.
    agreed: watch::Sender<bool>,
}
impl Drop for PendingListener {
    fn drop(&mut self) {
        let (Some(port), Ok(rt)) = (self.port.take(), tokio::runtime::Handle::try_current()) else { return };
        let (ssh, bind) = (self.ssh.clone(), self.bind.clone());
        rt.spawn(async move {
            if tokio::time::timeout(LATE_TIME, ssh.unlisten(&bind, port)).await.is_err() {
                ssh.close().await;
            }
        });
    }
}
impl CloseOnDrop {
    fn writer(&self) -> Result<&ChannelWriteHalf<client::Msg>> {
        self.0.as_ref().ok_or(Error::Cancelled)
    }
    /// It goes on after all.
    fn keep(mut self) -> Option<ChannelWriteHalf<client::Msg>> {
        self.0.take()
    }
}
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        let (Some(w), Ok(rt)) = (self.0.take(), tokio::runtime::Handle::try_current()) else { return };
        let keep = self.1.clone();
        rt.spawn(async move {
            let _ = w.close().await;
            drop(keep);
        });
    }
}

/// A stream that keeps its connection open.
struct Holding {
    io: russh::ChannelStream<client::Msg>,
    _keep: Ssh,
}
impl tokio::io::AsyncRead for Holding {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_read(cx, buf)
    }
}
impl tokio::io::AsyncWrite for Holding {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        b: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.io).poll_write(cx, b)
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Delayed {
        started: tokio::sync::Notify,
        release: tokio::sync::Notify,
        closed: tokio::sync::Notify,
        refuse: std::sync::atomic::AtomicBool,
        /// The server's end of the connection was dropped.
        gone: tokio::sync::Notify,
        /// Never answer a request for a session channel, but go on serving the connection.
        silent_session: std::sync::atomic::AtomicBool,
        replies: Mutex<Vec<russh::server::ChannelOpenHandle>>,
        /// Hold the confirmation of a session channel until released.
        slow_session: std::sync::atomic::AtomicBool,
        /// Open a connection back before answering a request to listen.
        early: std::sync::atomic::AtomicBool,
    }
    struct DelayedServer(Arc<Delayed>, Vec<Channel<russh::server::Msg>>);
    impl Drop for DelayedServer {
        fn drop(&mut self) {
            self.0.gone.notify_one();
        }
    }
    impl russh::server::Handler for DelayedServer {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> std::result::Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }
        async fn channel_open_direct_tcpip(
            &mut self,
            channel: Channel<russh::server::Msg>,
            _: &str,
            _: u32,
            _: &str,
            _: u32,
            reply: russh::server::ChannelOpenHandle,
            _: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            self.0.started.notify_one();
            self.0.release.notified().await;
            self.1.push(channel);
            reply.accept().await;
            Ok(())
        }
        async fn channel_open_session(
            &mut self,
            channel: Channel<russh::server::Msg>,
            reply: russh::server::ChannelOpenHandle,
            _: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            if self.0.silent_session.load(std::sync::atomic::Ordering::SeqCst) {
                self.0.started.notify_one();
                self.0.replies.lock().unwrap().push(reply);
                return Ok(());
            }
            if self.0.slow_session.load(std::sync::atomic::Ordering::SeqCst) {
                self.0.started.notify_one();
                self.0.release.notified().await;
            }
            self.1.push(channel);
            reply.accept().await;
            Ok(())
        }
        async fn channel_close(
            &mut self,
            _: russh::ChannelId,
            _: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            self.0.closed.notify_one();
            Ok(())
        }
        async fn tcpip_forward(
            &mut self,
            _: &str,
            port: &mut u32,
            session: &mut russh::server::Session,
        ) -> std::result::Result<bool, Self::Error> {
            use std::sync::atomic::Ordering;
            if self.0.early.load(Ordering::SeqCst) {
                // Sent ahead of the answer, as a listener left from before would be.
                session.channel_open_forwarded_tcpip("127.0.0.1", *port, "127.0.0.1", 1)?;
                return Ok(!self.0.refuse.load(Ordering::SeqCst));
            }
            self.0.started.notify_one();
            self.0.release.notified().await;
            if *port == 0 {
                *port = 12345;
            }
            Ok(true)
        }
        async fn cancel_tcpip_forward(
            &mut self,
            _: &str,
            _: u32,
            _: &mut russh::server::Session,
        ) -> std::result::Result<bool, Self::Error> {
            self.0.closed.notify_one();
            Ok(true)
        }
    }
    async fn delayed_server() -> (Ssh, Arc<Delayed>) {
        delayed_server_through(Arc::new(net::Tcp::default())).await
    }
    async fn delayed_server_through(dialer: Arc<dyn Dialer>) -> (Ssh, Arc<Delayed>) {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        let mut config = russh::server::Config::default();
        config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[9; 32]))];
        let config = Arc::new(config);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let delayed = Arc::new(Delayed::default());
        let handler = DelayedServer(delayed.clone(), Vec::new());
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let session = russh::server::run_stream(config, socket, handler).await.unwrap();
            let _ = session.await;
        });
        let target = Target {
            host: "127.0.0.1".into(),
            port,
            user: "user".into(),
            password: Some(Secret::new("password")),
            host_keys: HostKeyPolicy::AcceptNew,
            ..Target::default()
        };
        let env = Env {
            dialer,
            known: Arc::new(super::super::MemoryKnownHosts::default()),
            prompter: Arc::new(Quiet),
            x11: Arc::new(x11::ThisComputer),
        };
        (connect(&target, &env).await.unwrap(), delayed)
    }
    #[tokio::test]
    async fn a_channel_accepted_after_timeout_is_closed() {
        let (ssh, delayed) = delayed_server().await;
        let copy = ssh.clone();
        let call = tokio::spawn(async move {
            copy.direct_with_limit("example.com", 80, Duration::from_millis(100), LATE_TIME).await
        });
        delayed.started.notified().await;
        assert!(call.await.unwrap().is_err());
        delayed.release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), delayed.closed.notified()).await.unwrap();
        ssh.close().await;
    }
    #[tokio::test]
    async fn a_session_confirmed_after_the_command_gave_up_is_closed() {
        let (ssh, delayed) = delayed_server().await;
        delayed.slow_session.store(true, std::sync::atomic::Ordering::SeqCst);
        let copy = ssh.clone();
        let call = tokio::spawn(async move { copy.exec("true", None, 16, Duration::from_millis(100)).await });
        delayed.started.notified().await;
        assert!(call.await.unwrap().is_err());
        delayed.release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), delayed.closed.notified()).await.unwrap();
        ssh.close().await;
    }

    #[tokio::test]
    async fn a_session_never_confirmed_does_not_end_a_connection_others_use() {
        let (ssh, delayed) = delayed_server().await;
        delayed.slow_session.store(true, std::sync::atomic::Ordering::SeqCst);
        let short = Duration::from_millis(100);
        let answer = ssh.open_channel(None, short).unwrap();
        delayed.started.notified().await;
        drop(answer);
        // Far longer than the wait: another user of the connection is still there.
        tokio::time::sleep(short * 5).await;
        assert!(!ssh.is_closed());
        // The late confirmation is still closed.
        delayed.release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), delayed.closed.notified()).await.unwrap();
        assert!(!ssh.is_closed());
        ssh.close().await;
    }

    #[tokio::test]
    async fn session_requests_nobody_waits_for_do_not_keep_a_connection_open() {
        let (ssh, delayed) = delayed_server().await;
        delayed.silent_session.store(true, std::sync::atomic::Ordering::SeqCst);
        let short = Duration::from_millis(100);
        for _ in 0..2 {
            drop(ssh.open_channel(None, short).unwrap());
            delayed.started.notified().await;
        }
        // Nothing but the two requests is left of it, so it is ended though the server never answers them.
        drop(ssh);
        tokio::time::timeout(Duration::from_secs(5), delayed.gone.notified()).await.unwrap();
    }

    #[tokio::test]
    async fn a_channel_onwards_never_answered_does_not_end_a_connection_others_use() {
        let (ssh, delayed) = delayed_server().await;
        let short = Duration::from_millis(100);
        assert!(ssh.direct_with_limit("example.com", 80, short, short).await.is_err());
        // Far longer than the wait: this user of the connection is still there.
        tokio::time::sleep(short * 5).await;
        assert!(!ssh.is_closed());
        // The late confirmation is still closed.
        delayed.release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), delayed.closed.notified()).await.unwrap();
        assert!(!ssh.is_closed());
        ssh.close().await;
    }

    #[tokio::test]
    async fn a_request_given_up_on_is_listened_to_until_the_connection_is_gone() {
        use std::sync::atomic::Ordering::SeqCst;
        let network = Arc::new(Stalls::default());
        let (stalled, dropped) = (network.stalled.clone(), network.dropped.clone());
        let (ssh, delayed) = delayed_server_through(network).await;
        delayed.silent_session.store(true, SeqCst);
        drop(ssh.open_channel(None, Duration::from_millis(100)).unwrap());
        delayed.started.notified().await;
        // The goodbye can be queued but never sent, so asking alone would leave the connection as it is.
        stalled.store(true, SeqCst);
        let shared = ssh.shared.clone();
        drop(ssh);
        let ended = async {
            while !dropped.load(SeqCst) || shared.pending_opens.load(SeqCst) > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(CLOSE_TIME * 3, ended).await.unwrap();
    }

    #[tokio::test]
    async fn a_server_that_leaves_requests_unanswered_is_asked_for_only_so_many() {
        use std::sync::atomic::Ordering::SeqCst;
        let (ssh, delayed) = delayed_server().await;
        delayed.silent_session.store(true, SeqCst);
        for _ in 0..MAX_PENDING_OPENS {
            drop(ssh.open_channel(None, LATE_TIME).unwrap());
        }
        // Neither kind of channel is asked for any more, and nobody is kept waiting to hear so.
        let session = tokio::time::timeout(Duration::from_secs(2), ssh.session_channel()).await.unwrap();
        // Said in words the window knows, with the host before them, so they can be put in another language.
        let words = format!("127.0.0.1{NOT_ANSWERING}");
        assert!(matches!(session, Err(Error::Connect(said)) if said == words));
        let onwards =
            tokio::time::timeout(Duration::from_secs(2), ssh.direct("example.com", 80)).await.unwrap();
        assert!(matches!(onwards, Err(Error::Connect(said)) if said == words));
        assert!(!ssh.is_closed());
        // An answer makes room for another request.
        delayed.started.notified().await;
        let reply = delayed.replies.lock().unwrap().pop().unwrap();
        reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
        let room = async {
            while ssh.shared.pending_opens.load(SeqCst) == MAX_PENDING_OPENS {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), room).await.unwrap();
        drop(ssh.open_channel(None, LATE_TIME).unwrap());
        ssh.close().await;
    }

    #[tokio::test]
    async fn an_answer_that_comes_while_the_connection_is_ended_does_not_stop_that() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        /// Notes, when it is let go, whether the connection had been ended by then.
        struct Answer(Arc<AtomicBool>, Arc<AtomicBool>);
        impl Drop for Answer {
            fn drop(&mut self) {
                self.1.store(self.0.load(SeqCst), SeqCst);
            }
        }
        let (ended, kept_until_then) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let short = Duration::from_millis(50);
        // The answer comes after the wait is over and the ending has begun, but before it is done.
        let open = {
            let answer = Answer(ended.clone(), kept_until_then.clone());
            async move {
                tokio::time::sleep(short * 2).await;
                answer
            }
        };
        let end = {
            let ended = ended.clone();
            async move {
                tokio::time::sleep(short * 4).await;
                ended.store(true, SeqCst);
            }
        };
        assert!(answer_or_end(open, short, || false, end).await.is_none());
        assert!(ended.load(SeqCst), "ending the connection went on to its end");
        assert!(kept_until_then.load(SeqCst), "the channel was kept until the connection was gone");
    }

    #[tokio::test]
    async fn an_answer_in_time_or_on_a_connection_still_used_is_given_to_whoever_asked() {
        let short = Duration::from_millis(50);
        let never = std::future::pending::<()>();
        assert_eq!(answer_or_end(async { 1 }, short, || false, never).await, Some(1));
        let late = async {
            tokio::time::sleep(short * 3).await;
            2
        };
        let end = async { panic!("a connection something uses is not ended") };
        assert_eq!(answer_or_end(late, short, || true, end).await, Some(2));
    }

    #[tokio::test]
    async fn a_stream_onwards_keeps_its_connection_from_being_ended() {
        use std::sync::atomic::Ordering::SeqCst;
        let (ssh, delayed) = delayed_server().await;
        let copy = ssh.clone();
        let opening = tokio::spawn(async move { copy.direct("example.com", 80).await });
        delayed.started.notified().await;
        delayed.release.notify_one();
        let stream = opening.await.unwrap().unwrap();
        // A request the server never answers, and nothing left of the connection but the stream.
        delayed.silent_session.store(true, SeqCst);
        let short = Duration::from_millis(100);
        drop(ssh.open_channel(None, short).unwrap());
        delayed.started.notified().await;
        let ended = ssh.shared.ended.lock().unwrap().clone().unwrap();
        drop(ssh);
        // Far longer than the wait.
        tokio::time::sleep(short * 5).await;
        assert!(ended.has_changed().is_ok(), "the stream still uses the connection");
        drop(stream);
        // Only ever an error: when the connection, which holds the other end, is gone.
        let gone = async move {
            let mut ended = ended;
            while ended.changed().await.is_ok() {}
        };
        tokio::time::timeout(Duration::from_secs(5), gone).await.unwrap();
    }

    /// A network that can stop taking anything, and says when its connection is let go.
    #[derive(Default)]
    struct Stalls {
        stalled: Arc<std::sync::atomic::AtomicBool>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
    }
    impl Dialer for Stalls {
        fn dial<'a>(&'a self, host: &'a str, port: u16) -> crate::fs::BoxFuture<'a, Result<AnyStream>> {
            Box::pin(async move {
                let socket = tokio::net::TcpStream::connect((host, port)).await?;
                let (stalled, dropped) = (self.stalled.clone(), self.dropped.clone());
                Ok(Box::new(Stalling { socket, stalled, dropped }) as AnyStream)
            })
        }
    }
    struct Stalling {
        socket: tokio::net::TcpStream,
        stalled: Arc<std::sync::atomic::AtomicBool>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
    }
    impl Drop for Stalling {
        fn drop(&mut self) {
            self.dropped.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    impl tokio::io::AsyncRead for Stalling {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.socket).poll_read(cx, buf)
        }
    }
    impl tokio::io::AsyncWrite for Stalling {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            b: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            if self.stalled.load(std::sync::atomic::Ordering::SeqCst) {
                return std::task::Poll::Pending;
            }
            std::pin::Pin::new(&mut self.socket).poll_write(cx, b)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.socket).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.socket).poll_shutdown(cx)
        }
    }

    #[tokio::test]
    async fn a_disconnect_that_cannot_be_queued_closes_the_transport() {
        let network = Arc::new(Stalls::default());
        let (stalled, dropped) = (network.stalled.clone(), network.dropped.clone());
        let (ssh, _delayed) = delayed_server_through(network).await;
        stalled.store(true, std::sync::atomic::Ordering::SeqCst);
        // Far more requests than the connection's queue holds.
        for _ in 0..2000 {
            let copy = ssh.clone();
            tokio::spawn(async move { copy.handle.cancel_tcpip_forward("127.0.0.1", 1).await });
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        ssh.close().await;
        let ended = async {
            while !(ssh.is_closed() && dropped.load(std::sync::atomic::Ordering::SeqCst)) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), ended).await.unwrap();
    }

    #[tokio::test]
    async fn a_server_that_never_answers_a_channel_has_its_connection_ended_once_nobody_uses_it() {
        let (ssh, _delayed) = delayed_server().await;
        let short = Duration::from_millis(100);
        assert!(ssh.direct_with_limit("example.com", 80, short, short * 3).await.is_err());
        let ended = ssh.shared.ended.lock().unwrap().clone().unwrap();
        drop(ssh);
        // Only ever an error: when the connection, which holds the other end, is gone.
        let gone = async move {
            let mut ended = ended;
            while ended.changed().await.is_ok() {}
        };
        tokio::time::timeout(Duration::from_secs(5), gone).await.unwrap();
    }
    #[tokio::test]
    async fn a_server_that_never_answers_a_listen_request_has_its_connection_ended() {
        let (ssh, _delayed) = delayed_server().await;
        assert!(ssh.ask_to_listen("127.0.0.1", 12345, Duration::from_millis(100)).await.is_none());
        let ended = async {
            while !ssh.is_closed() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), ended).await.unwrap();
    }
    #[tokio::test]
    async fn a_listener_accepted_after_cancellation_is_closed_and_unclaimed() {
        for port in [0, 12345] {
            let (ssh, delayed) = delayed_server().await;
            let copy = ssh.clone();
            let call =
                tokio::spawn(async move { copy.listen("127.0.0.1", port, ("127.0.0.1".into(), 80)).await });
            delayed.started.notified().await;
            // A chosen port has its route before the server answers.
            let agreed = ssh.shared.routes.lock().unwrap().get(&u32::from(port)).map(|r| r.1.clone());
            call.abort();
            assert!(call.await.unwrap_err().is_cancelled());
            delayed.release.notify_one();
            tokio::time::timeout(Duration::from_secs(5), delayed.closed.notified()).await.unwrap();
            assert!(ssh.shared.routes.lock().unwrap().is_empty());
            // Nobody took the forward, so nothing that arrived for it was ever let through.
            assert!(agreed.is_none_or(|a| !*a.borrow()));
            ssh.close().await;
        }
    }
    #[tokio::test]
    async fn a_connection_ahead_of_the_servers_answer_goes_on_only_once_it_says_yes() {
        use std::sync::atomic::Ordering;
        for refuse in [true, false] {
            let (ssh, delayed) = delayed_server().await;
            delayed.early.store(true, Ordering::SeqCst);
            delayed.refuse.store(refuse, Ordering::SeqCst);
            let local = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let to = ("127.0.0.1".to_string(), local.local_addr().unwrap().port());
            let answer = ssh.listen("127.0.0.1", 12345, to).await;
            assert_eq!(answer.is_err(), refuse, "{answer:?}");
            let reached = tokio::time::timeout(Duration::from_millis(500), local.accept()).await;
            assert_eq!(reached.is_ok(), !refuse, "refused: {refuse}");
            ssh.close().await;
        }
    }
    #[tokio::test]
    async fn only_garbled_decryption_counts_as_a_wrong_passphrase() {
        use russh::keys::{Error as E, ssh_key::Error as K};
        assert!(wrong_passphrase(&E::SshKey(K::Crypto)));
        assert!(wrong_passphrase(&E::KeyIsCorrupt));
        assert!(!wrong_passphrase(&E::CouldNotReadKey));
        assert!(!wrong_passphrase(&E::SshKey(K::AlgorithmUnknown)));
        // A real key, encrypted, opened with the wrong passphrase.
        let kind = crate::tools::keygen::KeyKind::Ed25519;
        let made = crate::tools::keygen::generate(kind, "c".into(), Some(Secret::new("one"))).await.unwrap();
        let wrong = russh::keys::decode_secret_key(made.private.expose(), Some("two"));
        assert!(wrong.as_ref().is_err_and(wrong_passphrase), "{:?}", wrong.err());
    }
    #[test]
    fn weak_algorithms_only_when_asked_for() {
        let names =
            |l, p| preferred(l, p, false, &[]).kex.iter().map(|k| k.as_ref().to_string()).collect::<Vec<_>>();
        assert!(names(false, true).contains(&"mlkem768x25519-sha256".to_string()));
        assert!(!names(false, false).contains(&"mlkem768x25519-sha256".to_string()));
        assert!(!names(false, true).iter().any(|k| k.ends_with("sha1")));
        assert!(names(true, true).iter().any(|k| k == "diffie-hellman-group1-sha1"));
    }
    #[test]
    fn the_organisation_can_only_remove_algorithms() {
        let all = Target { legacy: true, ..Target::default() };
        let limited = Target {
            allowed: Allowed {
                kex: Some(vec!["curve25519-sha256".into(), "made-up".into()]),
                ciphers: Some(vec!["aes256-ctr".into(), "aes128-cbc".into()]),
                host_keys: Some(vec!["ssh-ed25519".into()]),
                macs: Some(vec!["hmac-sha2-256".into()]),
            },
            legacy: false,
            ..Target::default()
        };
        let p = offered(&limited, &[]);
        let kex: Vec<String> = p.kex.iter().map(|k| k.as_ref().to_string()).collect();
        // The method, and the markers that only say what the client supports.
        assert_eq!(kex.iter().filter(|k| !marker(k)).collect::<Vec<_>>(), ["curve25519-sha256"]);
        assert!(kex.iter().any(|k| marker(k)));
        // CBC is still only for a host that allows older algorithms.
        assert_eq!(p.cipher.iter().map(|c| c.as_ref()).collect::<Vec<_>>(), ["aes256-ctr"]);
        assert_eq!(p.key.iter().map(ToString::to_string).collect::<Vec<_>>(), ["ssh-ed25519"]);
        assert_eq!(p.mac.iter().map(|m| m.as_ref()).collect::<Vec<_>>(), ["hmac-sha2-256"]);
        assert!(check_offer(&p).is_ok());
        // Everything Shellglow offers today is in the settings' defaults, and nothing else: a new russh that offers
        // less must not go unnoticed. For the key exchange also in this order.
        let full = offered(&Target { post_quantum: true, ..all }, &[]);
        let schema = shellglow_policy::Schema::embedded();
        let default = |key: &str| schema.setting(key).unwrap().default.as_list().unwrap().to_vec();
        let sorted = |mut list: Vec<String>| {
            list.sort();
            list
        };
        let kex: Vec<String> =
            full.kex.iter().map(|k| k.as_ref().to_string()).filter(|k| !marker(k)).collect();
        assert_eq!(kex, default("ssh.kex"));
        let ciphers = full.cipher.iter().map(|c| c.as_ref().to_string()).collect();
        assert_eq!(sorted(ciphers), sorted(default("ssh.ciphers")));
        let keys = full.key.iter().map(ToString::to_string).collect();
        assert_eq!(sorted(keys), sorted(default("ssh.host_key_algorithms")));
        let macs = full.mac.iter().map(|m| m.as_ref().to_string()).collect();
        assert_eq!(sorted(macs), sorted(default("ssh.macs")));
        // A limit that leaves none is refused before connecting, naming the setting.
        let none = Target {
            allowed: Allowed { macs: Some(vec!["hmac-md5".into()]), ..Allowed::default() },
            ..Target::default()
        };
        let e = check_offer(&offered(&none, &[])).unwrap_err().to_string();
        assert!(e.contains("ssh.macs"), "{e}");
    }

    #[test]
    fn no_algorithm_in_common_names_the_setting_and_shows_only_plain_names() {
        let e = Driver::from(russh::Error::NoCommonAlgo {
            kind: russh::AlgorithmKind::Cipher,
            ours: vec!["aes256-ctr".into()],
            theirs: vec!["aes128-ctr".into(), "evil[31m".into()],
        });
        assert!(
            e.0.contains("ssh.ciphers") && e.0.contains("aes256-ctr") && e.0.contains("aes128-ctr"),
            "{}",
            e.0
        );
        assert!(!e.0.contains(''));
    }

    /// A server that offers one cipher only and takes any password.
    struct OneCipher;
    impl russh::server::Handler for OneCipher {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> std::result::Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }
    }

    async fn one_cipher_server() -> u16 {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        let mut config = russh::server::Config::default();
        config.methods = russh::MethodSet::from([russh::MethodKind::Password].as_slice());
        config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[9; 32]))];
        config.preferred =
            russh::Preferred { cipher: Cow::Borrowed(&[cipher::AES_128_CTR]), ..russh::Preferred::DEFAULT };
        let config = Arc::new(config);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, s, OneCipher).await {
                        let _ = session.await;
                    }
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn a_server_whose_only_cipher_is_not_allowed_is_refused_with_the_list_named() {
        let port = one_cipher_server().await;
        let env = Env {
            dialer: Arc::new(net::Tcp::default()),
            known: Arc::new(super::super::MemoryKnownHosts::default()),
            prompter: Arc::new(Quiet),
            x11: Arc::new(x11::ThisComputer),
        };
        let target = |ciphers: &[&str]| Target {
            host: "127.0.0.1".into(),
            port,
            user: "jo".into(),
            password: Some(Secret::new("pw")),
            host_keys: HostKeyPolicy::AcceptNew,
            allowed: Allowed {
                ciphers: Some(ciphers.iter().map(ToString::to_string).collect()),
                ..Allowed::default()
            },
            ..Target::default()
        };
        // Allowed: it connects.
        assert!(connect(&target(&["aes128-ctr", "aes256-ctr"]), &env).await.is_ok());
        // Removed by policy: no cipher in common, and the message says which list.
        let e = match connect(&target(&["aes256-ctr", "chacha20-poly1305@openssh.com"]), &env).await {
            Ok(_) => panic!("connected without a common cipher"),
            Err(e) => e.to_string(),
        };
        assert!(e.contains("ssh.ciphers") && e.contains("aes128-ctr"), "{e}");
    }

    #[test]
    fn a_known_kind_of_key_is_asked_for_first() {
        let p = preferred(false, true, false, &["ecdsa-sha2-nistp384".into()]);
        assert_eq!(p.key.first().unwrap().to_string(), "ecdsa-sha2-nistp384");
        let p = preferred(false, true, false, &["ssh-rsa".into()]);
        assert!(p.key.first().unwrap().clone().is_rsa());
    }
    #[test]
    fn compression_starts_only_after_signing_in_and_off_means_off() {
        let names = |on| {
            preferred(false, true, on, &[])
                .compression
                .iter()
                .map(|c| c.as_ref().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(false), ["none"]);
        assert_eq!(names(true), ["zlib@openssh.com", "none"]);
    }

    struct Quiet;
    impl Prompter for Quiet {
        fn ask(&self, _: Question) -> crate::fs::BoxFuture<'_, Answer> {
            Box::pin(async { Answer::Cancel })
        }
        fn log(&self, _: String) {}
    }

    #[tokio::test]
    async fn the_end_of_a_connection_is_told() {
        use crate::servers::{ServerConfig, ServerGuard, ServerKind};
        let config = ServerConfig {
            user: Some("joe".into()),
            password: Some(Secret::new("pw")),
            ..ServerConfig::new(ServerKind::Ssh, std::env::temp_dir())
        };
        let server = crate::servers::start(config, ServerGuard::loopback_only()).await.unwrap();
        let target = Target {
            host: "127.0.0.1".into(),
            port: server.addr().port(),
            user: "joe".into(),
            password: Some(Secret::new("pw")),
            host_keys: HostKeyPolicy::AcceptNew,
            ..Target::default()
        };
        let env = Env {
            dialer: Arc::new(net::Tcp::default()),
            known: Arc::new(super::super::MemoryKnownHosts::default()),
            prompter: Arc::new(Quiet),
            x11: Arc::new(x11::ThisComputer),
        };
        let ssh = connect(&target, &env).await.unwrap();
        // Still connected: nothing to tell yet.
        assert!(tokio::time::timeout(Duration::from_millis(200), ssh.closed()).await.is_err());
        server.stop().await;
        tokio::time::timeout(Duration::from_secs(10), ssh.closed()).await.expect("the end was never told");
        assert!(ssh.is_closed());
    }

    #[tokio::test]
    async fn an_x11_program_shows_our_cookie_before_anything_is_opened() {
        let fake = "07".repeat(16);
        let mut hello = vec![b'l', 0, 11, 0, 0, 0, 18, 0, 16, 0, 0, 0];
        hello.extend_from_slice(x11::COOKIE.as_bytes());
        hello.extend_from_slice(&[0, 0]);
        let (mut a, mut b) = tokio::io::duplex(256);
        let mut good = hello.clone();
        good.extend_from_slice(&[7; 16]);
        b.write_all(&good).await.unwrap();
        assert_eq!(x11_hello(&mut a, &fake).await, Some(good));
        let mut wrong = hello;
        wrong.extend_from_slice(&[8; 16]);
        b.write_all(&wrong).await.unwrap();
        assert_eq!(x11_hello(&mut a, &fake).await, None);
        // Silence is given up on by the caller's clock; a closed channel at once.
        drop(b);
        assert_eq!(x11_hello(&mut a, &fake).await, None);
    }

    /// An SSH server that opens a channel of each kind towards us as soon as we are signed in, and tells how many
    /// were refused.
    struct OpensChannels(tokio::sync::mpsc::UnboundedSender<(&'static str, bool)>);
    impl russh::server::Handler for OpensChannels {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> std::result::Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }
        async fn auth_succeeded(
            &mut self,
            session: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            let (h, tell) = (session.handle(), self.0.clone());
            tokio::spawn(async move {
                let here = "127.0.0.1";
                let _ = tell.send(("session", h.channel_open_session().await.is_err()));
                let _ = tell.send(("direct", h.channel_open_direct_tcpip(here, 1, here, 1).await.is_err()));
                let _ = tell.send(("direct socket", h.channel_open_direct_streamlocal("/s").await.is_err()));
                let _ =
                    tell.send(("forwarded", h.channel_open_forwarded_tcpip(here, 1, here, 1).await.is_err()));
                let _ = tell
                    .send(("forwarded socket", h.channel_open_forwarded_streamlocal("/s").await.is_err()));
                let _ = tell.send(("agent", h.channel_open_agent().await.is_err()));
                let _ = tell.send(("x11", h.channel_open_x11(here, 1).await.is_err()));
            });
            Ok(())
        }
    }

    /// Signed in to a server on this computer that does what `handler` says.
    async fn signed_in_to<H: russh::server::Handler + Send + 'static>(handler: H) -> Ssh
    where
        H::Error: std::fmt::Debug,
    {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        let mut config = russh::server::Config::default();
        config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[9; 32]))];
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let session = russh::server::run_stream(Arc::new(config), socket, handler).await.unwrap();
            let _ = session.await;
        });
        let target = Target {
            host: "127.0.0.1".into(),
            port,
            user: "user".into(),
            password: Some(Secret::new("password")),
            host_keys: HostKeyPolicy::AcceptNew,
            ..Target::default()
        };
        let env = Env {
            dialer: Arc::new(net::Tcp::default()),
            known: Arc::new(super::super::MemoryKnownHosts::default()),
            prompter: Arc::new(Refused::default()),
            x11: Arc::new(x11::ThisComputer),
        };
        connect(&target, &env).await.unwrap()
    }

    #[tokio::test]
    async fn a_server_can_not_open_channels_nobody_asked_for() {
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
        let ssh = signed_in_to(OpensChannels(tell)).await;
        for _ in 0..7 {
            let (kind, refused) =
                tokio::time::timeout(Duration::from_secs(10), told.recv()).await.unwrap().unwrap();
            assert!(refused, "a {kind} channel was accepted");
        }
        ssh.close().await;
    }

    /// An SSH server whose shell and commands print [`FLOOD`] bytes as fast as they are taken.
    struct Floods;
    const FLOOD: usize = 6 << 20;
    impl Floods {
        fn print(channel: russh::ChannelId, session: &russh::server::Session) {
            let handle = session.handle();
            tokio::spawn(async move {
                let _ = handle.data(channel, vec![b'x'; FLOOD]).await;
                let _ = handle.close(channel).await;
            });
        }
    }
    impl russh::server::Handler for Floods {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> std::result::Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }
        async fn channel_open_session(
            &mut self,
            _: Channel<russh::server::Msg>,
            reply: russh::server::ChannelOpenHandle,
            _: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            reply.accept().await;
            Ok(())
        }
        async fn shell_request(
            &mut self,
            channel: russh::ChannelId,
            session: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            Self::print(channel, session);
            Ok(())
        }
        async fn exec_request(
            &mut self,
            channel: russh::ChannelId,
            _: &[u8],
            session: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            session.channel_success(channel)?;
            Self::print(channel, session);
            Ok(())
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn output_that_waited_comes_in_small_pieces() {
        let ssh = signed_in_to(Floods).await;
        let time = Duration::from_secs(30);
        // Read late, so that output waits: the queue of a terminal is only a brake while each piece is small.
        let shell = ShellRequest { term: "xterm".into(), env: Vec::new(), command: None };
        let mut link = ssh.shell(&shell, || (80, 24)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let (mut all, mut biggest) = (0, 0);
        while let Some(FromRemote::Data(b)) = tokio::time::timeout(time, link.rx.recv()).await.unwrap() {
            all += b.len();
            biggest = biggest.max(b.len());
        }
        assert_eq!(all, FLOOD);
        assert!(biggest <= PIECE, "the terminal was given {biggest} bytes at once");

        let seen = Mutex::new((0, 0));
        ssh.exec_watched("flood", None, 1024, time, &|_, piece| {
            let mut seen = seen.lock().unwrap();
            if seen.0 == 0 {
                std::thread::sleep(Duration::from_millis(500));
            }
            *seen = (seen.0 + piece.len(), seen.1.max(piece.len()));
        })
        .await
        .unwrap();
        let (all, biggest) = *seen.lock().unwrap();
        assert_eq!(all, FLOOD);
        assert!(biggest <= PIECE, "who watches a command was given {biggest} bytes at once");
        ssh.close().await;
    }

    /// An SSH server that notes each X11 request and, asked for a shell, opens one X11 channel back showing
    /// the cookie it was given.
    struct WantsX11 {
        asked: tokio::sync::mpsc::UnboundedSender<String>,
        cookie: Vec<u8>,
        /// Say no to X11 forwarding, as a server with it turned off does.
        refuses: bool,
    }
    fn x11_hello_bytes(cookie: &[u8]) -> Vec<u8> {
        let mut v = vec![b'l', 0, 11, 0, 0, 0, 18, 0, 16, 0, 0, 0];
        v.extend_from_slice(x11::COOKIE.as_bytes());
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(cookie);
        v
    }
    impl russh::server::Handler for WantsX11 {
        type Error = russh::Error;
        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> std::result::Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }
        async fn channel_open_session(
            &mut self,
            _: Channel<russh::server::Msg>,
            reply: russh::server::ChannelOpenHandle,
            _: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            reply.accept().await;
            Ok(())
        }
        async fn x11_request(
            &mut self,
            channel: russh::ChannelId,
            _: bool,
            _: &str,
            cookie: &str,
            _: u32,
            session: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            let _ = self.asked.send(cookie.to_string());
            if self.refuses {
                return session.channel_failure(channel);
            }
            session.channel_success(channel)?;
            self.cookie =
                (0..16).filter_map(|i| u8::from_str_radix(cookie.get(2 * i..2 * i + 2)?, 16).ok()).collect();
            Ok(())
        }
        async fn shell_request(
            &mut self,
            _: russh::ChannelId,
            session: &mut russh::server::Session,
        ) -> std::result::Result<(), Self::Error> {
            if self.cookie.is_empty() {
                return Ok(());
            }
            let handle = session.handle();
            let hello = x11_hello_bytes(&self.cookie);
            tokio::spawn(async move {
                if let Ok(channel) = handle.channel_open_x11("127.0.0.1", 1).await {
                    let mut c = channel.into_stream();
                    let _ = c.write_all(&hello).await;
                    // Kept open until the other side is done with it.
                    let _ = c.read(&mut [0u8; 1]).await;
                }
            });
            Ok(())
        }
    }

    /// An X server on a port of this computer, with an xauth that answers as told.
    struct FakeX {
        port: u16,
        cookie: std::result::Result<[u8; 16], x11::NoUntrusted>,
        made: std::sync::atomic::AtomicUsize,
        later: Later,
        screen: tokio::task::AbortHandle,
    }
    impl x11::Local for FakeX {
        fn display(&self) -> x11::Display {
            x11::Display { host: "127.0.0.1".into(), number: self.port - 6000, socket: None }
        }
        fn untrusted_cookie<'a>(
            &'a self,
            _: &'a x11::Display,
        ) -> crate::fs::BoxFuture<'a, std::result::Result<zeroize::Zeroizing<Vec<u8>>, x11::NoUntrusted>>
        {
            let n = self.made.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut cookie = self.cookie.clone().map(|c| zeroize::Zeroizing::new(c.to_vec()));
            if n >= 1 {
                match self.later {
                    Later::NoCookie => cookie = Err(x11::NoUntrusted::Failed("expired".into())),
                    // The X server goes away just after the cookie is made.
                    Later::ScreenGone => self.screen.abort(),
                    // The X server has gone already, so xauth can't ask it for a cookie.
                    Later::ScreenGoneFirst => {
                        self.screen.abort();
                        cookie = Err(x11::NoUntrusted::Failed("unable to open display".into()));
                    }
                    Later::Same | Later::ServerRefuses => {}
                }
            }
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                cookie
            })
        }
    }

    /// What goes wrong for the next X11 program, after the one that showed it could be done.
    #[derive(Clone, Copy, PartialEq)]
    enum Later {
        Same,
        NoCookie,
        ScreenGone,
        ScreenGoneFirst,
        /// The server says no to forwarding.
        ServerRefuses,
    }

    #[derive(Default)]
    struct Refused(
        Mutex<Vec<x11::NoUntrusted>>,
        Mutex<Vec<x11::NoUntrusted>>,
        std::sync::atomic::AtomicUsize,
    );
    impl Prompter for Refused {
        fn ask(&self, _: Question) -> crate::fs::BoxFuture<'_, Answer> {
            Box::pin(async { Answer::Cancel })
        }
        fn log(&self, _: String) {}
        fn x11_refused(&self, why: x11::NoUntrusted) {
            self.0.lock().unwrap().push(why);
        }
        fn x11_program_refused(&self, why: x11::NoUntrusted) {
            self.1.lock().unwrap().push(why);
        }
        fn x11_server_refused(&self) {
            self.2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Open a shell with X11 forwarding on. Gives what the server was asked, and the X server's connections.
    async fn x11_shell(
        untrusted: bool,
        cookie: std::result::Result<[u8; 16], x11::NoUntrusted>,
        later: Later,
    ) -> (Option<String>, Option<Vec<u8>>, Vec<x11::NoUntrusted>, Vec<x11::NoUntrusted>, usize, usize) {
        use russh::keys::ssh_key::private::Ed25519Keypair;
        // A display needs a port from 6000 up: any the system gives is.
        let screen = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let xport = screen.local_addr().unwrap().port();
        let (seen, mut programs) = tokio::sync::mpsc::unbounded_channel();
        let screen = tokio::spawn(async move {
            while let Ok((mut socket, _)) = screen.accept().await {
                let seen = seen.clone();
                tokio::spawn(async move {
                    // 48 bytes with a cookie, 12 when this computer's own X server needs none.
                    let mut first = vec![0; 1024];
                    if let Ok(n @ 1..) = socket.read(&mut first).await {
                        first.truncate(n);
                        let _ = seen.send(first);
                    }
                });
            }
        });
        let mut config = russh::server::Config::default();
        config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[9; 32]))];
        let config = Arc::new(config);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (asked, mut requests) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = WantsX11 { asked, cookie: Vec::new(), refuses: later == Later::ServerRefuses };
            let session = russh::server::run_stream(config, socket, handler).await.unwrap();
            let _ = session.await;
        });
        let target = Target {
            host: "127.0.0.1".into(),
            port,
            user: "user".into(),
            password: Some(Secret::new("password")),
            host_keys: HostKeyPolicy::AcceptNew,
            x11: true,
            x11_untrusted: untrusted,
            ..Target::default()
        };
        let refused = Arc::new(Refused::default());
        let local = Arc::new(FakeX {
            port: xport,
            cookie,
            made: Default::default(),
            later,
            screen: screen.abort_handle(),
        });
        let env = Env {
            dialer: Arc::new(net::Tcp::default()),
            known: Arc::new(super::super::MemoryKnownHosts::default()),
            prompter: refused.clone(),
            x11: local.clone(),
        };
        let ssh = connect(&target, &env).await.unwrap();
        let shell = ShellRequest { term: "xterm".into(), env: Vec::new(), command: None };
        let _link = ssh.shell(&shell, || (80, 24)).await.unwrap();
        let wait = Duration::from_millis(700);
        let program = tokio::time::timeout(wait, programs.recv()).await.ok().flatten();
        // Windows takes a while to say no to a port nobody listens on.
        for _ in 0..80 {
            let server_said = refused.2.load(std::sync::atomic::Ordering::SeqCst);
            if later == Later::Same || !refused.1.lock().unwrap().is_empty() || server_said > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let request = requests.try_recv().ok();
        let why = refused.0.lock().unwrap().clone();
        let program_why = refused.1.lock().unwrap().clone();
        let made = local.made.load(std::sync::atomic::Ordering::SeqCst);
        let server_refused = refused.2.load(std::sync::atomic::Ordering::SeqCst);
        ssh.close().await;
        (request, program, why, program_why, made, server_refused)
    }

    #[tokio::test]
    async fn untrusted_forwarding_reaches_the_x_server_with_the_untrusted_cookie_only() {
        let (request, program, why, _, made, _) = x11_shell(true, Ok([5; 16]), Later::Same).await;
        assert!(
            request.is_some_and(|c| c.len() == 32 && c != "05".repeat(16)),
            "the server sees a made-up one"
        );
        assert!(program.unwrap().ends_with(&[5; 16]));
        assert!(why.is_empty(), "{why:?}");
        // Once to know it can be done, once for the program: a cookie left unused is forgotten by the X server.
        assert_eq!(made, 2);
    }

    #[tokio::test]
    async fn untrusted_forwarding_that_cannot_be_set_up_forwards_nothing_and_says_why() {
        for why in [x11::NoUntrusted::NoXauth, x11::NoUntrusted::Failed("no SECURITY".into())] {
            let (request, program, said, program_said, _, _) =
                x11_shell(true, Err(why.clone()), Later::Same).await;
            assert_eq!((request, program), (None, None), "never as trusted instead");
            assert_eq!((said, program_said.len()), (vec![why], 0));
        }
    }

    #[tokio::test]
    async fn one_x11_program_turned_away_is_told_as_that_program_not_as_forwarding_off() {
        // The cookie can't be made for the program, or the X server went away since: its channel closes, nothing
        // is shown to the X server, and it isn't said that forwarding is off.
        for (later, why) in [
            (Later::NoCookie, x11::NoUntrusted::Failed("expired".into())),
            (Later::ScreenGone, x11::NoUntrusted::NoServer),
            // No cookie because the X server went away first: said as that, since the programs already connected
            // went with it. A cookie that fails while the X server still answers stays that program's trouble.
            (Later::ScreenGoneFirst, x11::NoUntrusted::NoServer),
        ] {
            let (request, program, said, program_said, ..) = x11_shell(true, Ok([5; 16]), later).await;
            assert!(request.is_some() && program.is_none());
            assert_eq!((said.len(), program_said), (0, vec![why]));
        }
    }

    #[tokio::test]
    async fn trusted_forwarding_asks_xauth_for_nothing() {
        let (request, program, why, _, made, server_said) =
            x11_shell(false, Err(x11::NoUntrusted::NoXauth), Later::Same).await;
        assert!(request.is_some() && program.is_some());
        assert_eq!((why.len(), made, server_said), (0, 0, 0));
    }

    #[tokio::test]
    async fn a_server_that_refuses_x11_forwarding_is_said() {
        let (request, program, why, _, _, server_said) =
            x11_shell(false, Err(x11::NoUntrusted::NoXauth), Later::ServerRefuses).await;
        assert!(request.is_some() && program.is_none());
        assert_eq!((why.len(), server_said), (0, 1));
    }

    #[test]
    fn a_server_may_open_only_so_many_channels_to_us() {
        let slots = Slots::default();
        let held: Vec<_> = (0..MAX_SERVER_CHANNELS).map(|_| slots.take().unwrap()).collect();
        assert!(slots.take().is_none());
        drop(held);
        assert!(slots.take().is_some());
    }

    #[test]
    fn output_is_capped() {
        let (mut v, mut t) = (Vec::new(), false);
        keep(&mut v, b"abcdef", 4, &mut t);
        assert_eq!((v.as_slice(), t), (&b"abcd"[..], true));
    }
}

#[cfg(test)]
mod end_tests {
    use super::super::ended;
    use super::*;

    #[test]
    fn what_the_server_said_as_it_left_is_kept_short_and_safe() {
        assert_eq!(server_said(""), ended::SERVER_CLOSED);
        assert_eq!(server_said("  "), ended::SERVER_CLOSED);
        assert_eq!(server_said("idle too long"), format!("{}idle too long", ended::SERVER_SAID));
        // Nothing that would move the cursor or hide text reaches the screen.
        let shown = server_said("bye\u{1b}[2J\u{202e}now");
        assert!(!shown.contains('\u{1b}') && !shown.contains('\u{202e}'), "{shown:?}");
        assert!(server_said(&"x".repeat(500)).len() <= ended::SERVER_SAID.len() + 200);
    }

    #[test]
    fn a_connection_that_stopped_answering_is_told_apart_from_one_lost() {
        assert_eq!(gone_because(ended::TIMED_OUT), ended::TIMED_OUT);
        assert_eq!(gone_because(crate::error::HUNG_UP), ended::LOST);
        assert_eq!(gone_because("anything else"), ended::LOST);
        let timed_out: Driver = russh::Error::KeepaliveTimeout.into();
        assert_eq!(timed_out.0, ended::TIMED_OUT);
    }

    #[test]
    fn signals_are_named_as_servers_name_them() {
        assert_eq!(signal_text(&russh::Sig::TERM), "TERM");
        assert_eq!(signal_text(&russh::Sig::Custom("XCPU\u{1b}".into())), "XCPU");
    }

    #[tokio::test]
    async fn a_session_closed_alone_or_with_its_connection_says_which() {
        let shared = Shared::default();
        assert_eq!(why_gone(&shared, true).await, ended::SESSION_CLOSED);
        assert_eq!(why_gone(&shared, false).await, ended::LOST);
        *shared.gone.lock().unwrap() = Some(ended::TIMED_OUT.into());
        assert_eq!(why_gone(&shared, true).await, ended::TIMED_OUT);
    }
}
