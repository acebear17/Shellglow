// SPDX-License-Identifier: GPL-3.0-only
//! RDP as a remote desktop: IronRDP behind [`Remote`] (ADR 0038 §2, ADR 0040 §1-§8).
//!
//! The order of a connection is fixed: the server is asked what it protects the session with, TLS starts,
//! the certificate is judged, and only then does the sign-in (NLA) happen. A certificate nobody accepted
//! never sees the password.

mod clip;
mod session;
#[cfg(test)]
pub(crate) mod tests;

use super::{Clipboard, Exposure, Input, Kind, Quality, Remote, RemoteEvent, Screen, Security, fit_size};
use crate::fs::BoxFuture;
use crate::secret::Secret;
use crate::transfer::net::{BoxStream, Tls, TrustCertificate, UntrustedCertificate, hex, in_time};
use crate::{Error, Result};
use ironrdp_connector::{ClientConnector, Config, ConnectorError, Credentials, DesktopSize, ServerName};
use ironrdp_pdu::gcc::KeyboardType;
use ironrdp_pdu::rdp::capability_sets::{BitmapCodecs, MajorPlatformType, client_codecs_capabilities};
use ironrdp_pdu::rdp::client_info::{PerformanceFlags, TimezoneInfo};
use ironrdp_tokio::TokioFramed;
use sha2::{Digest, Sha256};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;

/// The keyboard the session is given: US. Text is sent as text, and shortcuts as the key a character has on
/// this layout (see [`super::keys`]), so what arrives doesn't depend on this computer's own layout. A server
/// that types by pressing keys, as xrdp does, needs the session to keep the one it was given.
const KEYBOARD_LAYOUT_US: u32 = 0x0409;

/// Makes the TLS settings for a connection: the system's rules, with a say for certificates those reject.
pub type MakeTls = Arc<dyn Fn(Option<TrustCertificate>) -> Result<Tls> + Send + Sync>;

/// How to reach, sign in to and show an RDP server.
#[derive(Clone)]
pub struct RdpOptions {
    /// The server's name, which its certificate is checked against.
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Secret,
    pub domain: Option<String>,
    /// The size of the remote screen to ask for.
    pub width: u16,
    pub height: u16,
    /// The scale of this screen in percent, which the remote one is asked to match.
    pub scale: u32,
    /// Bits for each pixel: 16, 24 or 32.
    pub color_depth: u8,
    pub quality: Quality,
    /// Refuse a server that doesn't sign in before the session starts.
    pub require_nla: bool,
    /// Which way clipboard text may go. Off: the clipboard's channel is not opened at all.
    pub clipboard: Clipboard,
    /// How long each step of connecting may take.
    pub timeout: Duration,
    pub max_pixels: usize,
    /// The screen to draw on, when one is there already (a session made again); otherwise a new one.
    pub screen: Option<Arc<Screen>>,
    pub tls: MakeTls,
}

impl RdpOptions {
    pub fn new(host: &str, username: &str, password: Secret) -> Self {
        Self {
            host: host.into(),
            port: 3389,
            username: username.into(),
            password,
            domain: None,
            width: 1280,
            height: 800,
            scale: 100,
            color_depth: 32,
            quality: Quality::Balanced,
            require_nla: false,
            clipboard: Clipboard::Off,
            timeout: Duration::from_secs(20),
            max_pixels: super::MAX_PIXELS,
            screen: None,
            tls: Arc::new(Tls::new),
        }
    }
}

/// A certificate the system doesn't trust, for the one who decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub host: String,
    pub port: u16,
    /// SHA-256 of the certificate, as lowercase hex.
    pub fingerprint: String,
    /// Why the system didn't trust it.
    pub reason: String,
}

/// Decides about a certificate the system doesn't trust (ADR 0040 §3). Asked after TLS started and before
/// anything is sent over it. An error refuses the connection.
pub trait Judge: Send + Sync {
    fn certificate<'a>(&'a self, shown: &'a Shown) -> BoxFuture<'a, Result<()>>;
}

/// Refuses every certificate the system doesn't trust.
pub struct OnlyTrusted;
impl Judge for OnlyTrusted {
    fn certificate<'a>(&'a self, shown: &'a Shown) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            Err(Error::HostKey(format!(
                "{}: its certificate isn't trusted by this computer ({})",
                shown.host, shown.reason
            )))
        })
    }
}

/// A stream that may be named from several threads, as IronRDP asks of one. It is still only ever used by
/// one at a time: reading and writing need it exclusively, and that is all it does.
pub(super) struct Shareable(Mutex<BoxStream>);

impl Shareable {
    fn new(stream: BoxStream) -> Self {
        Self(Mutex::new(stream))
    }
    fn stream(self: Pin<&mut Self>) -> Pin<&mut BoxStream> {
        Pin::new(self.get_mut().0.get_mut().unwrap_or_else(PoisonError::into_inner))
    }
    fn into_inner(self) -> BoxStream {
        self.0.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

impl AsyncRead for Shareable {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        self.stream().poll_read(cx, buf)
    }
}

impl AsyncWrite for Shareable {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        self.stream().poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.stream().poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.stream().poll_shutdown(cx)
    }
}

fn performance(quality: Quality) -> PerformanceFlags {
    let plain = PerformanceFlags::DISABLE_WALLPAPER
        | PerformanceFlags::DISABLE_FULLWINDOWDRAG
        | PerformanceFlags::DISABLE_MENUANIMATIONS;
    match quality {
        Quality::Best => {
            PerformanceFlags::ENABLE_FONT_SMOOTHING | PerformanceFlags::ENABLE_DESKTOP_COMPOSITION
        }
        Quality::Balanced => plain | PerformanceFlags::ENABLE_FONT_SMOOTHING,
        Quality::Low => plain | PerformanceFlags::DISABLE_THEMING | PerformanceFlags::DISABLE_CURSOR_SHADOW,
    }
}

fn config(o: &RdpOptions) -> Config {
    let (width, height) = fit_size(o.width, o.height);
    let depth = match o.color_depth {
        16 => 16,
        24 => 24,
        _ => 32,
    };
    // The newer picture codec needs every colour; with fewer, the plain compressed pictures are used.
    let codecs = if depth == 32 { client_codecs_capabilities(&[]).ok() } else { None };
    Config {
        desktop_size: DesktopSize { width, height },
        desktop_scale_factor: o.scale.clamp(100, 500),
        // TLS with the server's own sign-in screen, unless only NLA will do. RDP's old encryption is never
        // offered: it protects nothing from someone in the middle.
        enable_tls: !o.require_nla,
        enable_credssp: true,
        credentials: Credentials::UsernamePassword {
            username: o.username.clone(),
            password: o.password.expose().to_string(),
        },
        domain: o.domain.clone().filter(|d| !d.trim().is_empty()),
        client_build: 0,
        client_name: "Shellglow".into(),
        keyboard_type: KeyboardType::IbmEnhanced,
        keyboard_subtype: 0,
        keyboard_functional_keys_count: 12,
        keyboard_layout: KEYBOARD_LAYOUT_US,
        ime_file_name: String::new(),
        bitmap: Some(ironrdp_connector::BitmapConfig {
            lossy_compression: o.quality != Quality::Best,
            color_depth: depth,
            codecs: codecs.unwrap_or_else(|| BitmapCodecs(Vec::new())),
        }),
        dig_product_id: String::new(),
        client_dir: String::new(),
        platform: if cfg!(windows) { MajorPlatformType::WINDOWS } else { MajorPlatformType::UNIX },
        hardware_id: None,
        request_data: None,
        // The name and password are for the server to sign in with. With NLA they are proven first and then
        // handed over inside it; without, they travel in the session's first message. Either way that is
        // after TLS started and the certificate was judged (see `connect`), never before.
        autologon: true,
        enable_audio_playback: false,
        performance_flags: performance(o.quality),
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        // The remote pointer's shape is given to the window, which draws it over the picture.
        enable_server_pointer: true,
        pointer_software_rendering: false,
    }
}

/// What went wrong while connecting, in words that don't need the protocol explained.
fn connecting(host: &str, e: &ConnectorError) -> Error {
    use ironrdp_connector::ConnectorErrorKind as K;
    let mut all = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        all.push_str(": ");
        all.push_str(&s.to_string());
        source = s.source();
    }
    match e.kind() {
        K::Credssp(_) => Error::Auth(format!("{host} refused the name or password")),
        // A server that refuses the sign-in says so with a status inside NLA's own messages, which arrives
        // here as an error of no particular kind.
        _ if all.contains("CredSSP") => Error::Auth(format!("{host} refused the name or password")),
        K::AccessDenied => Error::Auth(format!("{host} refused the sign-in")),
        K::Negotiation(_) => Error::Connect(format!(
            "{host} doesn't offer a protection this session accepts (TLS, or NLA when that is required): {all}"
        )),
        _ => Error::Connect(format!("{host}: {all}")),
    }
}

/// The key in a certificate, which NLA ties the sign-in to: a server in the middle with another certificate
/// can't pass the sign-in on.
fn public_key(der: &[u8]) -> Result<Vec<u8>> {
    use x509_cert::der::Decode;
    let cert = x509_cert::Certificate::from_der(der)
        .map_err(|_| Error::Protocol("the server's certificate can't be read".into()))?;
    cert.tbs_certificate
        .subject_public_key_info
        .subject_public_key
        .as_bytes()
        .map(<[u8]>::to_vec)
        .ok_or_else(|| Error::Protocol("the server's certificate has no usable key".into()))
}

/// Connects over a stream that already reaches the server: protection, certificate, sign-in, then the
/// session, which draws on the screen it returns events for.
pub async fn connect(
    stream: BoxStream,
    options: RdpOptions,
    judge: &dyn Judge,
) -> Result<(Arc<dyn Remote>, mpsc::Receiver<RemoteEvent>)> {
    let o = &options;
    let (inputs, incoming) = mpsc::channel(session::QUEUE);
    let mut connector = ClientConnector::new(config(o), std::net::SocketAddr::from(([0, 0, 0, 0], 0)));
    connector.attach_static_channel(
        ironrdp_dvc::DrdynvcClient::new().with_dynamic_channel(
            ironrdp_displaycontrol::client::DisplayControlClient::new(|_| Ok(Vec::new())),
        ),
    );
    let (tell, told) = mpsc::channel(64);
    let shared = Arc::new(clip::Shared::default());
    if o.clipboard != Clipboard::Off {
        let backend = clip::Backend::new(o.clipboard, shared.clone(), inputs.clone(), tell.clone());
        connector.attach_static_channel(ironrdp_cliprdr::CliprdrClient::new(Box::new(backend)));
    }

    let mut framed = TokioFramed::new(Shareable::new(stream));
    let begun = in_time(o.timeout, "the server's answer", async {
        ironrdp_tokio::connect_begin(&mut framed, &mut connector).await.map_err(|e| connecting(&o.host, &e))
    })
    .await?;
    let stream = framed.into_inner_no_leftover().into_inner();

    // The system's rules decide first. What they reject is let through the handshake and noted, so the
    // person can be asked before anything else is sent.
    let rejected: Arc<Mutex<Option<UntrustedCertificate>>> = Arc::default();
    let note = rejected.clone();
    let tls = (o.tls)(Some(Arc::new(move |c: &UntrustedCertificate| {
        *note.lock().unwrap_or_else(PoisonError::into_inner) = Some(c.clone());
        true
    })))?;
    let (stream, shown) = in_time(o.timeout, "starting TLS", tls.connect_shown(&o.host, stream)).await?;
    let fingerprint = hex(&Sha256::digest(&shown.certificate));
    let rejected = rejected.lock().unwrap_or_else(PoisonError::into_inner).take();
    let pinned = rejected.is_some();
    if let Some(c) = rejected {
        // The certificate the handshake ended with is the one that is judged.
        if c.fingerprint != fingerprint {
            return Err(Error::HostKey(format!("{}: the server showed two certificates", o.host)));
        }
        let shown =
            Shown { host: o.host.clone(), port: o.port, fingerprint: c.fingerprint, reason: c.reason };
        judge.certificate(&shown).await?;
    }

    let upgraded = ironrdp_tokio::mark_as_upgraded(begun, &mut connector);
    let nla = connector.should_perform_credssp();
    if o.require_nla && !nla {
        return Err(Error::Denied(format!(
            "{} doesn't sign in before the session starts (NLA), which is required",
            o.host
        )));
    }
    let key = public_key(&shown.certificate)?;
    // NLA signs in with NTLM, which needs no other server. Kerberos would need a domain's own (its KDC);
    // reaching one is not done, so none is offered a way to be asked.
    // IronRDP's sign-in can't move between threads while it waits, so it has a thread to itself.
    let (host, limit) = (o.host.clone(), o.timeout);
    let runtime = tokio::runtime::Handle::current();
    let signing_in = tokio::task::spawn_blocking(move || {
        runtime.block_on(in_time(limit, "signing in", async {
            let mut framed = TokioFramed::new(Shareable::new(stream));
            let name = ServerName::new(host.clone());
            let result =
                ironrdp_tokio::connect_finalize(upgraded, &mut framed, connector, name, key, None, None)
                    .await
                    .map_err(|e| connecting(&host, &e))?;
            Ok((result, framed.into_inner()))
        }))
    });
    let (result, (stream, leftover)) =
        signing_in.await.map_err(|_| Error::Connect(format!("{}: signing in stopped", o.host)))??;

    let size = result.desktop_size;
    if usize::from(size.width) * usize::from(size.height) > o.max_pixels {
        return Err(Error::Protocol(format!("the screen is too large ({} x {})", size.width, size.height)));
    }
    let screen = match o.screen.clone() {
        Some(screen) => {
            screen.resize(size.width, size.height)?;
            screen
        }
        None => Arc::new(Screen::new(size.width, size.height, o.max_pixels)?),
    };
    let security = Security {
        kind: Kind::Rdp,
        exposure: Exposure::Encrypted,
        protection: shown.protocol,
        nla: Some(nla),
        fingerprint: Some(fingerprint),
        pinned,
    };
    let allow = shared.clone();
    let run = session::Run::new(result, stream, leftover, screen, shared, incoming, tell, o.max_pixels);
    let task = tokio::spawn(run.serve());
    Ok((Arc::new(RdpRemote { inputs, security, shared: allow, task }), told))
}

struct RdpRemote {
    inputs: mpsc::Sender<session::Ask>,
    security: Security,
    shared: Arc<clip::Shared>,
    task: tokio::task::JoinHandle<()>,
}

impl Remote for RdpRemote {
    fn send(&self, input: Input) -> Result<()> {
        self.inputs
            .try_send(session::Ask::Input(input))
            .map_err(|_| Error::Connect("the remote desktop is not answering".into()))
    }
    fn security(&self) -> Security {
        self.security.clone()
    }
    fn name(&self) -> String {
        String::new()
    }
    fn resizes(&self) -> bool {
        true
    }
    fn clipboard(&self, mode: Clipboard) {
        self.shared.allow(mode);
    }
    fn close(&self) {
        // The session says goodbye and ends by itself; when it can't even take that, it is stopped.
        if self.inputs.try_send(session::Ask::Close).is_err() {
            self.task.abort();
        }
    }
}

impl Drop for RdpRemote {
    fn drop(&mut self) {
        self.close();
    }
}
