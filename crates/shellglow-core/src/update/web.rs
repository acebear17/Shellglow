// SPDX-License-Identifier: GPL-3.0-only
//! How the updater reaches GitHub. Tests give their own [`Web`].

use crate::Result;
use crate::fs::BoxFuture;
use crate::transfer::http::{Body, Endpoint, HttpClient, Request};
use crate::transfer::net::{Dial, Tls};
use std::time::Duration;

/// Reads more of an answer.
pub trait Chunks: Send {
    /// The next bytes; empty at the end.
    fn next(&mut self) -> BoxFuture<'_, Result<Vec<u8>>>;
}

/// An answer to a request.
pub struct Fetched {
    pub status: u16,
    /// Where a redirect points.
    pub location: Option<String>,
    /// The size the server gives, when it gives one.
    pub length: Option<u64>,
    pub body: Box<dyn Chunks>,
}

/// Gets things from the web over HTTPS.
pub trait Web: Send + Sync {
    /// Gets `target` (a path, with its query) from `host`, following no redirect.
    fn get<'a>(&'a self, host: &'a str, target: &'a str, accept: &'a str) -> BoxFuture<'a, Result<Fetched>>;
}

/// The real one: HTTPS through the connections the app makes, certificates checked by the system's rules.
pub struct GitHub {
    client: HttpClient,
    agent: String,
}

impl GitHub {
    pub fn new(dial: Dial) -> Result<Self> {
        let client = HttpClient::new(dial, Tls::new(None)?, Duration::from_secs(30));
        Ok(Self { client, agent: format!("Shellglow/{}", env!("CARGO_PKG_VERSION")) })
    }
}

struct Stream(Body);

impl Chunks for Stream {
    fn next(&mut self) -> BoxFuture<'_, Result<Vec<u8>>> {
        Box::pin(self.0.chunk(256 * 1024))
    }
}

impl Web for GitHub {
    fn get<'a>(&'a self, host: &'a str, target: &'a str, accept: &'a str) -> BoxFuture<'a, Result<Fetched>> {
        Box::pin(async move {
            let to = Endpoint { https: true, host: host.to_string(), port: 443 };
            let mut headers = vec![
                ("User-Agent".to_string(), self.agent.clone()),
                ("Accept".to_string(), accept.to_string()),
            ];
            if host == "api.github.com" {
                headers.push(("X-GitHub-Api-Version".to_string(), "2022-11-28".to_string()));
            }
            let request = Request { method: "GET", target, headers: &headers, body: &[] };
            let answer = self.client.send(&to, &request).await?;
            Ok(Fetched {
                status: answer.status,
                location: answer.header("location").map(str::to_string),
                length: answer.header("content-length").and_then(|n| n.trim().parse().ok()),
                body: Box::new(Stream(answer.body)),
            })
        })
    }
}
