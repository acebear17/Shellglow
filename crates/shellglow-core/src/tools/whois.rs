// SPDX-License-Identifier: GPL-3.0-only
//! Who a domain or an address is registered to (the whois protocol, TCP port 43).

use super::Cancel;
use super::portscan::resolve;
use crate::{Error, Result};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Clone, Debug)]
pub struct WhoisOptions {
    /// Where to ask first, `host` or `host:port`.
    pub server: String,
    /// How many times to follow "ask that server instead".
    pub follow: usize,
    pub timeout: Duration,
}

impl Default for WhoisOptions {
    fn default() -> Self {
        Self { server: "whois.iana.org".into(), follow: 3, timeout: Duration::from_secs(10) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub server: String,
    pub text: String,
}

const MOST_BYTES: u64 = 1 << 20;

/// Ask, following referrals. The last answer is the most detailed one.
pub async fn lookup(query: &str, options: &WhoisOptions, cancel: &Cancel) -> Result<Vec<Answer>> {
    let query = query.trim();
    if query.is_empty() || query.len() > 255 || query.chars().any(char::is_control) {
        return Err(Error::Invalid("not a domain name or an address".into()));
    }
    let mut answers: Vec<Answer> = Vec::new();
    let mut server = options.server.clone();
    for _ in 0..=options.follow {
        let work = tokio::time::timeout(options.timeout, ask(&server, query));
        let result = match cancel.guard(work).await? {
            Ok(result) => result,
            Err(_) => Err(Error::Connect(format!("{server} did not answer"))),
        };
        match result {
            Ok(text) => answers.push(Answer { server: server.clone(), text }),
            // Keep what we have when only a later server is unreachable.
            Err(_) if !answers.is_empty() => break,
            Err(e) => return Err(e),
        }
        // Always the whois port: an answer must not send us to some other service. Only a server whose port the
        // person typed may name others with one.
        let own_port = options.server.contains(':');
        let plain = |next: String| {
            if own_port { next } else { next.split(':').next().unwrap_or_default().to_string() }
        };
        match answers.last().and_then(|a| referral(&a.text)).map(plain) {
            Some(next) if !answers.iter().any(|a| a.server.eq_ignore_ascii_case(&next)) => server = next,
            _ => break,
        }
    }
    Ok(answers)
}

async fn ask(server: &str, query: &str) -> Result<String> {
    let (host, port) = match server.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => {
            (host, port.parse().map_err(|_| Error::Invalid(format!("\"{server}\" is not a server")))?)
        }
        _ => (server, 43),
    };
    let ip = resolve(host).await?;
    let stream = TcpStream::connect(SocketAddr::new(ip, port)).await;
    let mut stream = stream.map_err(|e| Error::Connect(format!("{server}: {e}")))?;
    stream.write_all(format!("{query}\r\n").as_bytes()).await?;
    let mut bytes = Vec::new();
    stream.take(MOST_BYTES).read_to_end(&mut bytes).await?;
    // Answers come from strangers: keep only plain text and line breaks.
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    Ok(text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect())
}

/// The server this answer says to ask next.
pub fn referral(text: &str) -> Option<String> {
    let keys = ["refer", "whois", "registrar whois server", "referralserver", "whois server"];
    text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        if !keys.contains(&key.trim().to_ascii_lowercase().as_str()) {
            return None;
        }
        let value = value.trim();
        let value = value.split_once("://").map_or(value, |(_, rest)| rest);
        let value = value.split('/').next()?.trim().to_ascii_lowercase();
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
        (!value.is_empty() && value.chars().all(plain)).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn server(answer: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0; 256];
                let n = stream.read(&mut buffer).await.unwrap();
                assert_eq!(&buffer[..n], b"example.test\r\n");
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        address
    }

    #[test]
    fn referrals_are_found() {
        assert_eq!(
            referral("domain: TEST\nrefer:        whois.nic.test\n").as_deref(),
            Some("whois.nic.test")
        );
        assert_eq!(
            referral("   Registrar WHOIS Server: https://whois.reg.test/x\n").as_deref(),
            Some("whois.reg.test")
        );
        assert_eq!(referral("ReferralServer:  rwhois://r.test:4321\n").as_deref(), Some("r.test:4321"));
        assert_eq!(referral("refer: bad host\nrefer:\n"), None);
    }

    #[tokio::test]
    async fn referrals_are_followed() {
        let last = server("Registrant: \u{1b}[31mAna\r\n".into()).await;
        let first = server(format!("refer: {last}\n")).await;
        let options = WhoisOptions { server: first.clone(), ..WhoisOptions::default() };
        let answers = lookup("example.test", &options, &Cancel::new()).await.unwrap();
        assert_eq!(answers.iter().map(|a| &a.server).collect::<Vec<_>>(), [&first, &last]);
        assert_eq!(answers[1].text, "Registrant: [31mAna\n");
    }

    #[tokio::test]
    async fn circles_end_and_bad_questions_are_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let own = address.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0; 256];
                let _ = stream.read(&mut buffer).await;
                stream.write_all(format!("refer: {own}\n").as_bytes()).await.unwrap();
            }
        });
        let options = WhoisOptions { server: address, ..WhoisOptions::default() };
        assert_eq!(lookup("example.test", &options, &Cancel::new()).await.unwrap().len(), 1);
        for bad in ["", "a\r\nb"] {
            assert!(matches!(lookup(bad, &options, &Cancel::new()).await, Err(Error::Invalid(_))));
        }
    }
}
