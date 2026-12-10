// SPDX-License-Identifier: GPL-3.0-only
//! Assistants on the web (ADR 0016). Claude.ai, ChatGPT and others reach tools from their own servers, so they
//! need an address on the internet. Shellglow listens on this computer only and runs no server of its own: the
//! person's tunnel (cloudflared, Tailscale Funnel...) makes it reachable. The address holds a key that is new
//! each time this is turned on, and every call still goes through the gate as the program "web", with its own
//! rules and the same questions.

use crate::endpoint::EndpointError;
use crate::server::ShellglowServer;
use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full, Limited};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use shellglow_core::access::Gate;
use shellglow_core::access::programs::WEB;
use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

/// Where the key goes in the address.
const PREFIX: &str = "/mcp/";
/// Connections at once; each call is limited again by the gate.
const MAX_CONNECTIONS: usize = 32;
const MAX_BODY: usize = 1 << 20;
const HEADER_TIME: Duration = Duration::from_secs(10);
const BODY_TIME: Duration = Duration::from_secs(10);
/// Conversations at once.
const MAX_SESSIONS: usize = 16;

/// The listening door for assistants on the web. Dropping it closes the door and every conversation.
pub struct WebDoor {
    local: SocketAddr,
    key: Zeroizing<String>,
    stop: CancellationToken,
    task: JoinHandle<()>,
}

impl WebDoor {
    /// Listen on this computer, at `port` (0 picks a free one). `key` is the key Shellglow gave the program
    /// "web"; only an address with it gets an answer. Call it from inside a Tokio runtime.
    pub async fn start(gate: Arc<Gate>, port: u16, key: Zeroizing<String>) -> Result<Self, EndpointError> {
        let listener =
            TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await.map_err(|e| {
                if e.kind() == std::io::ErrorKind::AddrInUse { EndpointError::InUse } else { e.into() }
            })?;
        let local = listener.local_addr()?;
        let stop = CancellationToken::new();
        let config = StreamableHttpServerConfig::default()
            // A tunnel brings its own host name; the key in the address is what keeps others out.
            .disable_allowed_hosts()
            .with_max_request_body_bytes(MAX_BODY)
            .with_cancellation_token(stop.child_token());
        let for_service = gate.clone();
        let sessions = Arc::new(Semaphore::new(MAX_SESSIONS));
        let seats = sessions.clone();
        let service = StreamableHttpService::new(
            move || {
                // Never a conversation without the web program: it would be one with no rules of its own.
                let program = for_service.program(WEB).ok_or_else(|| std::io::Error::other("closed"))?;
                let seat = seats.clone().try_acquire_owned().map_err(|_| std::io::Error::other("full"))?;
                Ok(ShellglowServer::new(for_service.clone(), Some(program)).holding(seat))
            },
            Arc::new(LocalSessionManager::default()),
            config,
        );
        let door = Door { gate, service, sessions };
        let task = tokio::spawn(accept(listener, door, stop.clone()));
        Ok(Self { local, key, stop, task })
    }

    /// The address on this computer, key included. A tunnel points at it; show it, never store it.
    pub fn local_address(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("http://{}{PREFIX}{}", self.local, self.key.as_str()))
    }

    /// The same path on another host, such as the tunnel's.
    pub fn address_on(&self, origin: &str) -> Zeroizing<String> {
        Zeroizing::new(format!("{}{PREFIX}{}", origin.trim_end_matches('/'), self.key.as_str()))
    }

    pub fn port(&self) -> u16 {
        self.local.port()
    }
}

impl Drop for WebDoor {
    fn drop(&mut self) {
        self.stop.cancel();
        self.task.abort();
    }
}

type Service = StreamableHttpService<ShellglowServer, LocalSessionManager>;

/// What every connection answers with.
#[derive(Clone)]
struct Door {
    gate: Arc<Gate>,
    service: Service,
    /// Conversations at once. Each holds a place until it ends.
    sessions: Arc<Semaphore>,
}

async fn accept(listener: TcpListener, door: Door, stop: CancellationToken) {
    let room = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut talks = tokio::task::JoinSet::new();
    loop {
        let Ok(place) = room.clone().acquire_owned().await else { return };
        let accepted = tokio::select! {
            () = stop.cancelled() => return,
            a = listener.accept() => a,
        };
        let Ok((stream, _)) = accepted else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let (door, stop) = (door.clone(), stop.clone());
        talks.spawn(async move {
            let answer = service_fn(move |r| answer(door.clone(), r));
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(TokioTimer::new()).header_read_timeout(HEADER_TIME);
            let talk = http.serve_connection(TokioIo::new(stream), answer);
            tokio::select! {
                () = stop.cancelled() => {}
                _ = talk => {}
            }
            drop(place);
        });
        while talks.try_join_next().is_some() {}
    }
}

/// The same answer for a wrong key, a closed door, a full one and anything that went wrong: none of them tells a
/// stranger anything. The connection ends with it.
fn not_found() -> Response<BoxBody<Bytes, Infallible>> {
    let mut no = Response::new(Empty::<Bytes>::new().boxed());
    *no.status_mut() = StatusCode::NOT_FOUND;
    no.headers_mut().insert(hyper::header::CONNECTION, hyper::header::HeaderValue::from_static("close"));
    no
}

/// Only the address with the key gets an answer, and only while that key is the web program's and policy and
/// the person let assistants on the web in.
async fn answer(
    door: Door,
    request: Request<Incoming>,
) -> Result<Response<BoxBody<Bytes, Infallible>>, Infallible> {
    let key = request.uri().path().strip_prefix(PREFIX).unwrap_or_default();
    let ours = door.gate.identify(key).is_some_and(|p| p.id == WEB);
    // Without a session, it starts one: only while there is room.
    let starts = !request.headers().contains_key("mcp-session-id");
    if !ours
        || door.gate.closed_for(Some(WEB)).is_some()
        || (starts && door.sessions.available_permits() == 0)
    {
        return Ok(not_found());
    }
    // The whole body, in good time: a caller that sends slowly can't keep a place for as long as it likes.
    let (parts, body) = request.into_parts();
    let body = match tokio::time::timeout(BODY_TIME, Limited::new(body, MAX_BODY).collect()).await {
        Ok(Ok(b)) => b.to_bytes(),
        _ => return Ok(not_found()),
    };
    let response = door.service.handle(Request::from_parts(parts, Full::new(body))).await;
    if response.status().is_server_error() {
        return Ok(not_found());
    }
    Ok(response)
}
