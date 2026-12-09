// SPDX-License-Identifier: GPL-3.0-only
//! DNS lookups: the system's own resolver for addresses, and a small client for every other record type.

use super::netscan::ReverseNames;
use super::{CommandRunner, Platform};
use crate::fs::BoxFuture;
use crate::{Error, Result};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordType {
    A,
    Aaaa,
    Cname,
    Mx,
    Ns,
    Ptr,
    Soa,
    Srv,
    Txt,
}

impl RecordType {
    pub const ALL: [Self; 9] =
        [Self::A, Self::Aaaa, Self::Cname, Self::Mx, Self::Ns, Self::Ptr, Self::Soa, Self::Srv, Self::Txt];
    pub fn name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::Aaaa => "AAAA",
            Self::Cname => "CNAME",
            Self::Mx => "MX",
            Self::Ns => "NS",
            Self::Ptr => "PTR",
            Self::Soa => "SOA",
            Self::Srv => "SRV",
            Self::Txt => "TXT",
        }
    }
    fn code(self) -> u16 {
        match self {
            Self::A => 1,
            Self::Ns => 2,
            Self::Cname => 5,
            Self::Soa => 6,
            Self::Ptr => 12,
            Self::Mx => 15,
            Self::Txt => 16,
            Self::Aaaa => 28,
            Self::Srv => 33,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub kind: RecordType,
    pub ttl: u32,
    /// The value, as it is usually written: `10 mail.example.com`, `93.184.216.34`...
    pub value: String,
}

/// Every address the system's own resolver knows for `host`.
pub async fn addresses(host: &str) -> Result<Vec<IpAddr>> {
    let host = host.trim();
    let found = tokio::net::lookup_host((host, 0)).await;
    let found = found.map_err(|e| Error::NotFound(format!("{host}: {e}")))?;
    let mut all = Vec::new();
    for address in found.map(|a| a.ip()) {
        if !all.contains(&address) {
            all.push(address);
        }
    }
    Ok(all)
}

/// The DNS servers of the system `runner` reaches.
pub async fn system_servers(runner: &dyn CommandRunner, platform: Platform) -> Result<Vec<SocketAddr>> {
    let text = match platform {
        Platform::Linux => runner.run("cat", &["/etc/resolv.conf"]).await?,
        Platform::Windows => runner.run("netsh", &["interface", "ip", "show", "dnsservers"]).await?,
    };
    let lines = text.lines().filter(|l| platform == Platform::Windows || l.trim().starts_with("nameserver"));
    let mut servers = Vec::new();
    for word in lines.flat_map(str::split_whitespace) {
        if let Ok(ip) = word.parse::<IpAddr>()
            && !servers.contains(&SocketAddr::new(ip, 53))
        {
            servers.push(SocketAddr::new(ip, 53));
        }
    }
    Ok(servers)
}

/// The name that is asked to find out which host an address belongs to.
pub fn reverse_name(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, d] = ip.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        IpAddr::V6(ip) => {
            let digits: String = ip.octets().iter().map(|b| format!("{b:02x}")).collect();
            let parts: Vec<String> = digits.chars().rev().map(String::from).collect();
            format!("{}.ip6.arpa", parts.join("."))
        }
    }
}

/// Asks one DNS server.
#[derive(Clone, Debug)]
pub struct Resolver {
    pub server: SocketAddr,
    pub timeout: Duration,
}

impl Resolver {
    pub fn new(server: SocketAddr) -> Self {
        Self { server, timeout: Duration::from_secs(3) }
    }

    /// Ask for one kind of record. A name that does not exist is [`Error::NotFound`]; no records is empty.
    pub async fn query(&self, name: &str, kind: RecordType) -> Result<Vec<Record>> {
        let mut id = [0u8; 2];
        getrandom::fill(&mut id).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
        let question = encode_question(id, name, kind)?;
        let work = async {
            match decode_answer(&self.ask_udp(&question).await?, &question)? {
                Some(records) => Ok(records),
                // Too long for one packet: ask again over TCP.
                None => decode_answer(&self.ask_tcp(&question).await?, &question)?
                    .ok_or_else(|| Error::Protocol("the DNS answer was cut short".into())),
            }
        };
        tokio::time::timeout(self.timeout, work)
            .await
            .map_err(|_| Error::Connect(format!("DNS server {} did not answer", self.server)))?
    }

    async fn ask_udp(&self, question: &[u8]) -> Result<Vec<u8>> {
        let from: SocketAddr = match self.server {
            SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
            SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
        };
        let socket = UdpSocket::bind(from).await?;
        // A connected socket only hears from that server.
        socket.connect(self.server).await?;
        socket.send(question).await?;
        let mut buffer = vec![0; 4096];
        loop {
            let size = socket.recv(&mut buffer).await?;
            if buffer.get(..size).is_some_and(|answer| answers(answer, question)) {
                buffer.truncate(size);
                return Ok(buffer);
            }
        }
    }

    async fn ask_tcp(&self, question: &[u8]) -> Result<Vec<u8>> {
        let mut stream = TcpStream::connect(self.server).await?;
        let size = u16::try_from(question.len()).map_err(|_| Error::Invalid("name too long".into()))?;
        stream.write_all(&size.to_be_bytes()).await?;
        stream.write_all(question).await?;
        let size = stream.read_u16().await?;
        let mut answer = vec![0; size.into()];
        stream.read_exact(&mut answer).await?;
        Ok(answer)
    }
}

impl ReverseNames for Resolver {
    fn name(&self, ip: IpAddr) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            let records = self.query(&reverse_name(ip), RecordType::Ptr).await.ok()?;
            records.into_iter().find(|r| r.kind == RecordType::Ptr).map(|r| r.value)
        })
    }
}

fn encode_question(id: [u8; 2], name: &str, kind: RecordType) -> Result<Vec<u8>> {
    let bad = || Error::Invalid(format!("\"{name}\" is not a host name"));
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&id);
    out.extend_from_slice(&[1, 0, 0, 1, 0, 0, 0, 0, 0, 0]); // recursion wanted, one question
    let name = name.trim().trim_end_matches('.');
    if name.len() > 253 || name.is_empty() {
        return Err(bad());
    }
    for label in name.split('.') {
        let size = u8::try_from(label.len()).ok().filter(|n| (1..64).contains(n)).ok_or_else(bad)?;
        out.push(size);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&kind.code().to_be_bytes());
    out.extend_from_slice(&[0, 1]);
    Ok(out)
}

/// Whether `answer` is for `question`: the same id, and the same one question, whatever the case of
/// its name. An id alone is easy to guess.
fn answers(answer: &[u8], question: &[u8]) -> bool {
    let (Some(id), Some(asked)) = (question.get(..2), question.get(12..)) else { return false };
    answer.get(..2) == Some(id)
        && answer.get(4..6) == Some(&[0, 1])
        && answer.get(12..question.len()).is_some_and(|q| q.eq_ignore_ascii_case(asked))
}

/// None means the answer was cut short and has to be asked for again over TCP.
fn decode_answer(answer: &[u8], question: &[u8]) -> Result<Option<Vec<Record>>> {
    let broken = || Error::Protocol("the DNS answer makes no sense".into());
    let u16_at = |at: usize| {
        let bytes = answer.get(at..at + 2)?;
        Some(u16::from_be_bytes(bytes.try_into().ok()?))
    };
    let flags = u16_at(2).ok_or_else(broken)?;
    if !answers(answer, question) || flags & 0x8000 == 0 {
        return Err(broken());
    }
    match flags & 0xf {
        0 => {}
        3 => return Err(Error::NotFound("no such name".into())),
        2 => return Err(Error::Protocol("the DNS server had a problem".into())),
        5 => return Err(Error::Denied("the DNS server refused to answer".into())),
        code => return Err(Error::Protocol(format!("the DNS server answered with problem {code}"))),
    }
    if flags & 0x0200 != 0 {
        return Ok(None);
    }
    let mut at = 12;
    for _ in 0..u16_at(4).ok_or_else(broken)? {
        at = read_name(answer, at).ok_or_else(broken)?.1 + 4;
    }
    let mut records = Vec::new();
    for _ in 0..u16_at(6).ok_or_else(broken)? {
        let (name, next) = read_name(answer, at).ok_or_else(broken)?;
        let code = u16_at(next).ok_or_else(broken)?;
        let high = u16_at(next + 4).ok_or_else(broken)?;
        let low = u16_at(next + 6).ok_or_else(broken)?;
        let size = usize::from(u16_at(next + 8).ok_or_else(broken)?);
        at = next + 10 + size;
        if answer.len() < at {
            return Err(broken());
        }
        if let Some(kind) = RecordType::ALL.into_iter().find(|k| k.code() == code) {
            let value = read_value(answer, next + 10, size, kind).ok_or_else(broken)?;
            records.push(Record { name, kind, ttl: u32::from(high) << 16 | u32::from(low), value });
        }
    }
    Ok(Some(records))
}

/// The name at `at` and where it ends. Names may jump back to an earlier part of the message.
fn read_name(message: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut end = None;
    for _ in 0..128 {
        let size = usize::from(*message.get(at)?);
        match size {
            0 => {
                let name = if name.is_empty() { ".".to_string() } else { name };
                return Some((name, end.unwrap_or(at + 1)));
            }
            1..=63 => {
                if !name.is_empty() {
                    name.push('.');
                }
                let label = message.get(at + 1..at + 1 + size)?;
                name.extend(label.iter().map(|b| if b.is_ascii_graphic() { char::from(*b) } else { '?' }));
                at += 1 + size;
            }
            192.. => {
                end = end.or(Some(at + 2));
                at = (size & 0x3f) << 8 | usize::from(*message.get(at + 1)?);
            }
            _ => return None,
        }
    }
    None
}

fn read_value(message: &[u8], at: usize, size: usize, kind: RecordType) -> Option<String> {
    let data = message.get(at..at + size)?;
    let number = |from: usize, bytes: usize| {
        Some(data.get(from..from + bytes)?.iter().fold(0u64, |n, b| n << 8 | u64::from(*b)))
    };
    Some(match kind {
        RecordType::A => Ipv4Addr::from(<[u8; 4]>::try_from(data).ok()?).to_string(),
        RecordType::Aaaa => Ipv6Addr::from(<[u8; 16]>::try_from(data).ok()?).to_string(),
        RecordType::Cname | RecordType::Ns | RecordType::Ptr => read_name(message, at)?.0,
        RecordType::Mx => format!("{} {}", number(0, 2)?, read_name(message, at + 2)?.0),
        RecordType::Srv => {
            let (priority, weight, port) = (number(0, 2)?, number(2, 2)?, number(4, 2)?);
            format!("{priority} {weight} {port} {}", read_name(message, at + 6)?.0)
        }
        RecordType::Soa => {
            let (server, next) = read_name(message, at)?;
            let (contact, next) = read_name(message, next)?;
            let mut value = format!("{server} {contact}");
            for n in 0..5 {
                value.push_str(&format!(" {}", number(next.checked_sub(at)? + n * 4, 4)?));
            }
            value
        }
        RecordType::Txt => {
            let mut text = String::new();
            let mut from = 0;
            while from < size {
                let length = usize::from(*data.get(from)?);
                let part = String::from_utf8_lossy(data.get(from + 1..from + 1 + length)?);
                text.extend(part.chars().map(|c| if c.is_control() { ' ' } else { c }));
                from += 1 + length;
            }
            text
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::Recorded;
    use super::*;
    use tokio::net::TcpListener;

    /// The start of an answer: the question again, then a count of records.
    fn answer(question: &[u8], flags: u16, count: u8) -> Vec<u8> {
        let mut out = question.to_vec();
        out[2..4].copy_from_slice(&flags.to_be_bytes());
        out[7] = count;
        out
    }
    fn record(out: &mut Vec<u8>, kind: RecordType, data: &[u8]) {
        out.extend_from_slice(&[0xc0, 12]); // the name in the question
        out.extend_from_slice(&kind.code().to_be_bytes());
        out.extend_from_slice(&[0, 1, 0, 0, 1, 0x2c]);
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(data);
    }
    async fn serve(reply: impl Fn(&[u8]) -> Vec<u8> + Send + 'static) -> Resolver {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let server = socket.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buffer = [0; 512];
            while let Ok((n, from)) = socket.recv_from(&mut buffer).await {
                socket.send_to(b"noise", from).await.unwrap();
                socket.send_to(&reply(&buffer[..n]), from).await.unwrap();
            }
        });
        Resolver { server, timeout: Duration::from_secs(5) }
    }

    #[test]
    fn reverse_names() {
        assert_eq!(reverse_name("192.0.2.7".parse().unwrap()), "7.2.0.192.in-addr.arpa");
        let v6 = reverse_name("2001:db8::1".parse().unwrap());
        assert!(v6.starts_with("1.0.0.0.") && v6.ends_with("8.b.d.0.1.0.0.2.ip6.arpa"), "{v6}");
    }

    #[tokio::test]
    async fn the_system_knows_this_computer() {
        assert!(addresses("localhost").await.unwrap().iter().any(IpAddr::is_loopback));
    }

    #[tokio::test]
    async fn every_record_type_is_read() {
        let resolver = serve(|q| {
            let mut out = answer(q, 0x8180, 8);
            record(&mut out, RecordType::A, &[192, 0, 2, 1]);
            record(&mut out, RecordType::Aaaa, &"2001:db8::5".parse::<Ipv6Addr>().unwrap().octets());
            record(&mut out, RecordType::Mx, &[0, 10, 4, b'm', b'a', b'i', b'l', 0xc0, 12]);
            record(&mut out, RecordType::Txt, &[3, b'a', b' ', b'b', 2, 0x1b, b'c']);
            record(&mut out, RecordType::Cname, &[3, b'w', b'w', b'w', 0xc0, 12]);
            record(&mut out, RecordType::Srv, &[0, 1, 0, 2, 0, 80, 0xc0, 12]);
            let mut soa = vec![2, b'n', b's', 0xc0, 12, 1, b'h', 0];
            soa.extend((1u32..=5).flat_map(u32::to_be_bytes));
            record(&mut out, RecordType::Soa, &soa);
            record(&mut out, RecordType::Ns, &[0]);
            out
        })
        .await;
        let records = resolver.query("example.test.", RecordType::A).await.unwrap();
        let values: Vec<_> = records.iter().map(|r| r.value.as_str()).collect();
        assert_eq!(
            values,
            [
                "192.0.2.1",
                "2001:db8::5",
                "10 mail.example.test",
                "a b c",
                "www.example.test",
                "1 2 80 example.test",
                "ns.example.test h 1 2 3 4 5",
                "."
            ]
        );
        assert!(records.iter().all(|r| r.name == "example.test" && r.ttl == 300));
    }

    #[tokio::test]
    async fn reverse_lookups_give_a_name() {
        let resolver = serve(|q| {
            let mut out = answer(q, 0x8180, 1);
            record(&mut out, RecordType::Ptr, b"\x03nas\x04home\x00");
            out
        })
        .await;
        assert_eq!(resolver.name("192.0.2.1".parse().unwrap()).await.as_deref(), Some("nas.home"));
    }

    #[tokio::test]
    async fn problems_are_told_apart() {
        let missing = serve(|q| answer(q, 0x8183, 0)).await;
        assert!(matches!(missing.query("x.test", RecordType::A).await, Err(Error::NotFound(_))));
        let broken = serve(|q| {
            let mut out = answer(q, 0x8180, 1);
            out.extend_from_slice(&[0xc0, out.len() as u8]); // a name that points at itself
            out
        })
        .await;
        assert!(matches!(broken.query("x.test", RecordType::A).await, Err(Error::Protocol(_))));
        let long = "a".repeat(64);
        for bad in ["", "a..b", long.as_str()] {
            assert!(matches!(missing.query(bad, RecordType::A).await, Err(Error::Invalid(_))), "{bad}");
        }
    }

    #[tokio::test]
    async fn an_answer_to_another_question_is_not_believed() {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let resolver = Resolver { server: socket.local_addr().unwrap(), timeout: Duration::from_secs(5) };
        tokio::spawn(async move {
            let mut buffer = [0; 512];
            let (n, from) = socket.recv_from(&mut buffer).await.unwrap();
            let q = &buffer[..n];
            // Somebody guesses the id, but asks about another name.
            let mut forged = answer(q, 0x8180, 1);
            forged[13] ^= 0x01;
            record(&mut forged, RecordType::A, &[6, 6, 6, 6]);
            socket.send_to(&forged, from).await.unwrap();
            // Names may come back in another case (DNS 0x20); that is still the same question.
            let mut real = answer(q, 0x8180, 1);
            real[14] = real[14].to_ascii_uppercase();
            record(&mut real, RecordType::A, &[192, 0, 2, 1]);
            socket.send_to(&real, from).await.unwrap();
        });
        let records = resolver.query("example.test", RecordType::A).await.unwrap();
        assert_eq!(records.iter().map(|r| r.value.as_str()).collect::<Vec<_>>(), ["192.0.2.1"]);
    }

    #[tokio::test]
    async fn a_long_answer_is_asked_for_again_over_tcp() {
        // The same port on both protocols; try again if something else holds it.
        let (udp, tcp) = loop {
            let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
            if let Ok(udp) = UdpSocket::bind(tcp.local_addr().unwrap()).await {
                break (udp, tcp);
            }
        };
        let resolver = Resolver::new(tcp.local_addr().unwrap());
        tokio::spawn(async move {
            let mut buffer = [0; 512];
            let (n, from) = udp.recv_from(&mut buffer).await.unwrap();
            udp.send_to(&answer(&buffer[..n], 0x8380, 0), from).await.unwrap();
            let (mut stream, _) = tcp.accept().await.unwrap();
            let size = stream.read_u16().await.unwrap();
            let mut question = vec![0; size.into()];
            stream.read_exact(&mut question).await.unwrap();
            let mut out = answer(&question, 0x8180, 1);
            record(&mut out, RecordType::Txt, &[2, b'o', b'k']);
            stream.write_u16(out.len() as u16).await.unwrap();
            stream.write_all(&out).await.unwrap();
        });
        assert_eq!(resolver.query("big.test", RecordType::Txt).await.unwrap()[0].value, "ok");
    }

    #[tokio::test]
    async fn system_servers_come_from_the_system() {
        let runner = Recorded::new(&[
            ("cat /etc/resolv.conf", "# 9.9.9.9\nsearch lan\nnameserver 192.168.1.1\nnameserver fd00::1\n"),
            (
                "netsh interface ip show dnsservers",
                "Configuration for interface \"Ethernet\"\n    DNS servers configured through DHCP:  10.0.0.1\n                                          10.0.0.2\n    10.0.0.1\n",
            ),
        ]);
        let linux = system_servers(&runner, Platform::Linux).await.unwrap();
        assert_eq!(linux, ["192.168.1.1:53".parse().unwrap(), "[fd00::1]:53".parse().unwrap()]);
        let windows = system_servers(&runner, Platform::Windows).await.unwrap();
        assert_eq!(windows, ["10.0.0.1:53".parse().unwrap(), "10.0.0.2:53".parse().unwrap()]);
    }
}
