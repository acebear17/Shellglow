// SPDX-License-Identifier: GPL-3.0-only
//! FTP server (RFC 959, 2428, 3659). Transfers are always byte for byte; TYPE A is accepted but
//! doesn't translate line endings. Data connections only ever go to, or come from, the client's
//! own address.

use super::http::{allowed, in_all};
use super::root::{self, Item, combine};
use super::{Ctx, LOGIN_DELAY, within};
use crate::{Error, Result};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

const MAX_LINE: u64 = 4096;
const IDLE: Duration = Duration::from_secs(300);
const SIGN_IN: Duration = Duration::from_secs(60);
const DATA_WAIT: Duration = Duration::from_secs(30);
const MAX_LOGINS: u32 = 3;

pub(super) async fn client(stream: TcpStream, peer: SocketAddr, ctx: Ctx) -> Result<()> {
    let local = stream.local_addr()?.ip();
    let (read, write) = stream.into_split();
    let mut session = Session {
        ctx,
        local,
        peer,
        write,
        user: None,
        signed_in: false,
        failures: 0,
        folder: "/".into(),
        data: Data::None,
        offset: 0,
        rename_from: None,
    };
    let mut read = BufReader::new(read);
    session.reply(220, "Shellglow FTP server ready").await?;
    let opened = tokio::time::Instant::now();
    while let Some(line) = read_line(&mut read, session.wait(opened)).await? {
        let (verb, argument) = line.split_once(' ').unwrap_or((line.as_str(), ""));
        match session.command(&verb.to_ascii_uppercase(), argument).await {
            Ok(Next::Continue) => {}
            Ok(Next::End) => break,
            Err(e @ (Error::NotFound(_) | Error::Denied(_) | Error::Invalid(_) | Error::Unsupported(_))) => {
                session.reply(550, &e.to_string()).await?;
            }
            Err(Error::Protocol(text)) => session.reply(501, &text).await?,
            Err(Error::Connect(_)) => session.reply(425, "data connection failed").await?,
            Err(Error::Io(_)) => session.reply(451, "file problem").await?,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

async fn read_line(read: &mut BufReader<OwnedReadHalf>, wait: Duration) -> Result<Option<Zeroizing<String>>> {
    // It may hold the password.
    let mut line = Zeroizing::new(Vec::with_capacity(MAX_LINE as usize));
    let n = within(wait, read.take(MAX_LINE).read_until(b'\n', &mut line)).await?;
    if n == 0 {
        return Ok(None);
    }
    if !line.ends_with(b"\n") {
        return Err(Error::Protocol("command line too long".into()));
    }
    let text = std::str::from_utf8(&line).map_err(|_| Error::Protocol("command is not UTF-8".into()))?;
    Ok(Some(Zeroizing::new(text.trim_end_matches(['\r', '\n']).to_string())))
}

enum Next {
    Continue,
    End,
}

/// How the next transfer's data connection will be made.
enum Data {
    None,
    Passive(TcpListener),
    Active(SocketAddr),
}

struct Session {
    ctx: Ctx,
    local: IpAddr,
    peer: SocketAddr,
    write: OwnedWriteHalf,
    user: Option<String>,
    signed_in: bool,
    failures: u32,
    folder: String,
    data: Data,
    offset: u64,
    rename_from: Option<String>,
}

impl Session {
    /// How long the next command may take. Before signing in, a minute in all.
    fn wait(&self, opened: tokio::time::Instant) -> Duration {
        if self.signed_in { IDLE } else { SIGN_IN.saturating_sub(opened.elapsed()) }
    }

    async fn reply(&mut self, code: u16, text: &str) -> Result<()> {
        let text = text.replace(['\r', '\n'], " ");
        self.raw(&format!("{code} {text}\r\n")).await
    }

    async fn raw(&mut self, text: &str) -> Result<()> {
        // The control connection being gone ends the session, unlike a file problem.
        within(DATA_WAIT, self.write.write_all(text.as_bytes())).await.map_err(|_| Error::Cancelled)
    }

    fn path(&self, argument: &str) -> Result<String> {
        combine(&self.folder, argument)
    }

    async fn command(&mut self, verb: &str, argument: &str) -> Result<Next> {
        match verb {
            "USER" => {
                self.user = Some(argument.to_string());
                self.signed_in = false;
                self.reply(331, "password, please").await?;
            }
            "PASS" => return self.sign_in(argument).await,
            "QUIT" => {
                self.reply(221, "bye").await?;
                return Ok(Next::End);
            }
            "NOOP" => self.reply(200, "ok").await?,
            "SYST" => self.reply(215, "UNIX Type: L8").await?,
            "FEAT" => {
                let features = " EPRT\r\n EPSV\r\n MDTM\r\n MLST type*;size*;modify*;\r\n REST STREAM\r\n SIZE\r\n UTF8\r\n";
                self.raw(&format!("211-Features:\r\n{features}211 End\r\n")).await?;
            }
            "OPTS" => match argument.to_ascii_uppercase().as_str() {
                "UTF8 ON" | "UTF8" => self.reply(200, "always UTF-8").await?,
                _ => self.reply(501, "no such option").await?,
            },
            _ if !self.signed_in => self.reply(530, "sign in first").await?,
            _ => self.signed_in_command(verb, argument).await?,
        }
        Ok(Next::Continue)
    }

    async fn sign_in(&mut self, password: &str) -> Result<Next> {
        let Some(user) = self.user.take() else {
            self.reply(503, "send USER first").await?;
            return Ok(Next::Continue);
        };
        if self.ctx.login_ok(self.peer, &user, password) {
            self.signed_in = true;
            self.ctx.client(self.peer, format!("signed in as {user}"));
            self.reply(230, "welcome").await?;
            return Ok(Next::Continue);
        }
        tokio::time::sleep(LOGIN_DELAY).await;
        self.ctx.client(self.peer, "wrong user name or password");
        self.reply(530, "wrong user name or password").await?;
        self.failures += 1;
        Ok(if self.failures >= MAX_LOGINS { Next::End } else { Next::Continue })
    }

    async fn signed_in_command(&mut self, verb: &str, argument: &str) -> Result<()> {
        // REST counts for the very next transfer, RNFR for the very next RNTO.
        if !matches!(verb, "PASV" | "EPSV" | "PORT" | "EPRT" | "REST" | "RETR" | "STOR" | "TYPE") {
            self.offset = 0;
        }
        let rename_from = self.rename_from.take();
        match verb {
            "PWD" | "XPWD" => {
                let text = format!("\"{}\" is the current folder", self.folder.replace('"', "\"\""));
                self.reply(257, &text).await
            }
            "CWD" | "XCWD" => self.change_folder(argument).await,
            "CDUP" | "XCUP" => self.change_folder("..").await,
            "TYPE" => match argument.to_ascii_uppercase().as_str() {
                "I" | "L 8" | "A" | "A N" => self.reply(200, "ok").await,
                _ => self.reply(504, "only types A and I").await,
            },
            "STRU" if argument.eq_ignore_ascii_case("F") => self.reply(200, "ok").await,
            "MODE" if argument.eq_ignore_ascii_case("S") => self.reply(200, "ok").await,
            "ALLO" => self.reply(202, "not needed").await,
            "ABOR" => {
                self.data = Data::None;
                self.reply(226, "nothing to stop").await
            }
            "PASV" => self.passive().await,
            "EPSV" => self.extended_passive(argument).await,
            "PORT" => self.active(parse_port(argument)).await,
            "EPRT" => self.active(parse_extended_port(argument)).await,
            "LIST" | "NLST" | "MLSD" => self.list(verb, argument).await,
            "MLST" => {
                let path = self.path(argument)?;
                let meta = self.ctx.root.metadata(&path).await?;
                self.raw(&format!("250-Details\r\n {} {path}\r\n250 End\r\n", facts(&meta))).await
            }
            "SIZE" => {
                let (_, meta) = self.ctx.root.file(&self.path(argument)?).await?;
                self.reply(213, &meta.len().to_string()).await
            }
            "MDTM" => {
                let meta = self.ctx.root.metadata(&self.path(argument)?).await?;
                self.reply(213, &stamp(root::modified(&meta))).await
            }
            "REST" => match argument.parse() {
                Ok(offset) => {
                    self.offset = offset;
                    self.reply(350, "ready to resume").await
                }
                Err(_) => self.reply(501, "REST needs a number").await,
            },
            "RETR" => self.retrieve(argument).await,
            "STOR" => self.store(argument, false).await,
            "APPE" => self.store(argument, true).await,
            "DELE" => {
                self.ctx.writable()?;
                let entry = self.ctx.root.entry(&self.path(argument)?).await?;
                tokio::fs::remove_file(entry).await.map_err(|e| root::friendly(e.into()))?;
                self.done(verb, argument).await
            }
            "RMD" | "XRMD" => {
                self.ctx.writable()?;
                let entry = self.ctx.root.entry(&self.path(argument)?).await?;
                tokio::fs::remove_dir(entry).await.map_err(|e| root::friendly(e.into()))?;
                self.done(verb, argument).await
            }
            "MKD" | "XMKD" => {
                self.ctx.writable()?;
                let path = self.path(argument)?;
                let entry = self.ctx.root.entry(&path).await?;
                tokio::fs::create_dir(entry).await.map_err(|e| root::friendly(e.into()))?;
                self.ctx.client(self.peer, format!("{verb} {path}"));
                self.reply(257, &format!("\"{}\" created", path.replace('"', "\"\""))).await
            }
            "RNFR" => {
                self.ctx.writable()?;
                let path = self.path(argument)?;
                self.ctx.root.existing(&path).await?;
                self.rename_from = Some(path);
                self.reply(350, "to what name?").await
            }
            "RNTO" => {
                let Some(from) = rename_from else {
                    return self.reply(503, "send RNFR first").await;
                };
                let from = self.ctx.root.entry(&from).await?;
                let to = self.ctx.root.entry(&self.path(argument)?).await?;
                tokio::fs::rename(from, to).await.map_err(|e| root::friendly(e.into()))?;
                self.done(verb, argument).await
            }
            _ => self.reply(502, "command not supported").await,
        }
    }

    async fn done(&mut self, verb: &str, argument: &str) -> Result<()> {
        self.ctx.client(self.peer, format!("{verb} {argument}"));
        self.reply(250, "done").await
    }

    async fn change_folder(&mut self, argument: &str) -> Result<()> {
        let path = self.path(argument)?;
        if !self.ctx.root.metadata(&path).await?.is_dir() {
            return Err(Error::Invalid("not a folder".into()));
        }
        self.folder = path;
        self.reply(250, "ok").await
    }

    async fn listen(&mut self) -> Result<u16> {
        let listener = match passive_range(self.ctx.config.bind) {
            None => TcpListener::bind(SocketAddr::new(self.local, 0)).await?,
            Some(range) => {
                let mut found = None;
                for port in passive_order(range, random_start()) {
                    if let Ok(l) = TcpListener::bind(SocketAddr::new(self.local, port)).await {
                        found = Some(l);
                        break;
                    }
                }
                found.ok_or_else(|| Error::Connect("every port for sending files is in use".into()))?
            }
        };
        let port = listener.local_addr()?.port();
        self.data = Data::Passive(listener);
        Ok(port)
    }

    async fn passive(&mut self) -> Result<()> {
        let IpAddr::V4(ip) = self.local.to_canonical() else {
            return self.reply(425, "use EPSV over IPv6").await;
        };
        let port = self.listen().await?;
        let [a, b, c, d] = ip.octets();
        let [high, low] = port.to_be_bytes();
        self.reply(227, &format!("Entering Passive Mode ({a},{b},{c},{d},{high},{low})")).await
    }

    async fn extended_passive(&mut self, argument: &str) -> Result<()> {
        let wanted = if self.local.to_canonical().is_ipv4() { "1" } else { "2" };
        if argument.eq_ignore_ascii_case("ALL") {
            return self.reply(200, "ok").await;
        }
        if !argument.is_empty() && argument != wanted {
            return self.reply(522, &format!("use ({wanted})")).await;
        }
        let port = self.listen().await?;
        self.reply(229, &format!("Entering Extended Passive Mode (|||{port}|)")).await
    }

    /// Connect back to the client itself only: a client must not aim this server at someone else.
    async fn active(&mut self, to: Option<SocketAddr>) -> Result<()> {
        match to {
            None => self.reply(501, "that's not an address").await,
            Some(to) if to.ip().to_canonical() != self.peer.ip().to_canonical() || to.port() < 1024 => {
                self.reply(504, "only to your own address, port 1024 or higher").await
            }
            Some(to) => {
                self.data = Data::Active(to);
                self.reply(200, "ok").await
            }
        }
    }

    async fn connect(&mut self) -> Result<TcpStream> {
        let data = std::mem::replace(&mut self.data, Data::None);
        if matches!(data, Data::None) {
            return Err(Error::Connect("no data connection".into()));
        }
        self.reply(150, "opening the data connection").await?;
        let peer = self.peer.ip().to_canonical();
        let connecting = async {
            match data {
                Data::None => Err(std::io::ErrorKind::NotConnected.into()),
                Data::Active(to) => TcpStream::connect(to).await,
                Data::Passive(listener) => loop {
                    let (stream, from) = listener.accept().await?;
                    if from.ip().to_canonical() == peer {
                        break Ok(stream);
                    }
                },
            }
        };
        within(DATA_WAIT, connecting).await.map_err(|e| Error::Connect(e.to_string()))
    }

    async fn list(&mut self, verb: &str, argument: &str) -> Result<()> {
        // Clients send flags like `-la` out of habit.
        let mut argument = argument;
        while verb != "MLSD" && argument.starts_with('-') {
            argument = argument.split_once(' ').map_or("", |(_, rest)| rest);
        }
        let path = self.path(argument)?;
        let meta = self.ctx.root.metadata(&path).await?;
        let items = match meta.is_dir() {
            true => self.ctx.root.list(&path).await?,
            false => vec![Item { name: path.rsplit('/').next().unwrap_or_default().to_string(), meta }],
        };
        let mut text = String::new();
        for item in items {
            text.push_str(&match verb {
                "NLST" => item.name,
                "MLSD" => format!("{} {}", facts(&item.meta), item.name),
                _ => unix_line(&item),
            });
            text.push_str("\r\n");
        }
        let mut data = self.connect().await?;
        within(DATA_WAIT, data.write_all(text.as_bytes()))
            .await
            .map_err(|e| Error::Connect(e.to_string()))?;
        // Closing is what tells the client the list is complete.
        let _ = data.shutdown().await;
        self.reply(226, "done").await
    }

    async fn retrieve(&mut self, argument: &str) -> Result<()> {
        let offset = std::mem::take(&mut self.offset);
        let path = self.path(argument)?;
        let (full, _) = self.ctx.root.file(&path).await?;
        let mut file = tokio::fs::File::open(full).await.map_err(|e| root::friendly(e.into()))?;
        file.seek(std::io::SeekFrom::Start(offset)).await?;
        let left = file.metadata().await?.len().saturating_sub(offset);
        let mut data = self.connect().await?;
        let mut buffer = vec![0u8; 64 * 1024];
        // Each chunk within its own wait, and the whole within what its size allows, as HTTP does: a client that
        // takes a byte now and then must not hold its place for ever.
        let sending = async {
            loop {
                let n = file.read(&mut buffer).await?;
                if n == 0 {
                    break Ok(());
                }
                let chunk = buffer.get(..n).unwrap_or_default();
                within(DATA_WAIT, data.write_all(chunk)).await.map_err(|e| Error::Connect(e.to_string()))?;
            }
        };
        in_all(allowed(left), sending).await?;
        let _ = data.shutdown().await;
        self.ctx.client(self.peer, format!("RETR {path}"));
        self.reply(226, "done").await
    }

    async fn store(&mut self, argument: &str, append: bool) -> Result<()> {
        let offset = std::mem::take(&mut self.offset);
        self.ctx.writable()?;
        let path = self.path(argument)?;
        let full = self.ctx.root.target(&path).await?;
        // Nothing may be emptied for a transfer that can't happen.
        if matches!(self.data, Data::None) {
            return Err(Error::Connect("no data connection".into()));
        }
        let mut data = self.connect().await?;
        let started = tokio::time::Instant::now();
        let mut received = 0u64;
        if !append && offset == 0 {
            // The old file stays until the new one is whole.
            let mut upload = self.ctx.root.upload(&path).await?;
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                let wait = next_wait(started, tokio::time::Instant::now(), received);
                let n =
                    within(wait, data.read(&mut buffer)).await.map_err(|e| Error::Connect(e.to_string()))?;
                if n == 0 {
                    break;
                }
                received += n as u64;
                upload.write(buffer.get(..n).unwrap_or_default()).await?;
            }
            upload.commit().await?;
            self.ctx.client(self.peer, format!("STOR {path}"));
            return self.reply(226, "done").await;
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(full)
            .await
            .map_err(|e| root::friendly(e.into()))?;
        let mut at = match append {
            true => file.seek(std::io::SeekFrom::End(0)).await?,
            false => {
                // Resuming replaces whatever came after that point.
                let keep = offset.min(file.metadata().await?.len());
                file.set_len(keep).await?;
                file.seek(std::io::SeekFrom::Start(keep)).await?
            }
        };
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let wait = next_wait(started, tokio::time::Instant::now(), received);
            let n = within(wait, data.read(&mut buffer)).await.map_err(|e| Error::Connect(e.to_string()))?;
            if n == 0 {
                break;
            }
            received += n as u64;
            // Added to or resumed, one file still may only grow so large.
            if !root::fits(at, n as u64) {
                return Err(root::too_large().into());
            }
            file.write_all(buffer.get(..n).unwrap_or_default()).await?;
            at += n as u64;
        }
        file.flush().await?;
        self.ctx.client(self.peer, format!("{} {path}", if append { "APPE" } else { "STOR" }));
        self.reply(226, "done").await
    }
}

/// How long the next read of a file coming in may wait: [`DATA_WAIT`] at most, and never past what the bytes
/// received since `started` allow in all ([`allowed`], as HTTP has): its size isn't known before it ends.
fn next_wait(started: tokio::time::Instant, now: tokio::time::Instant, received: u64) -> Duration {
    started
        .checked_add(allowed(received))
        .map_or(DATA_WAIT, |until| DATA_WAIT.min(until.saturating_duration_since(now)))
}

/// The ports files are sent on: any the system picks for this computer alone; the fixed range the firewall lets in
/// when other computers may connect.
fn passive_range(bind: IpAddr) -> Option<(u16, u16)> {
    if super::is_loopback(bind) { None } else { Some(super::FTP_PASSIVE) }
}

/// Every port of the range once, from `start` on, so the next client's port isn't guessed from the last one.
fn passive_order((first, last): (u16, u16), start: u16) -> impl Iterator<Item = u16> {
    let count = u32::from(last.saturating_sub(first)) + 1;
    let start = u32::from(start) % count;
    (0..count).filter_map(move |i| u16::try_from(u32::from(first) + (start + i) % count).ok())
}

fn random_start() -> u16 {
    let mut b = [0u8; 2];
    // Without random numbers the range is tried from its start, which still works.
    let _ = getrandom::fill(&mut b);
    u16::from_le_bytes(b)
}

/// `h1,h2,h3,h4,p1,p2`
fn parse_port(text: &str) -> Option<SocketAddr> {
    let numbers: Vec<u8> = text.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let [a, b, c, d, high, low] = numbers.try_into().ok()?;
    Some(SocketAddr::new(Ipv4Addr::new(a, b, c, d).into(), u16::from_be_bytes([high, low])))
}

/// `|1|127.0.0.1|5000|`
fn parse_extended_port(text: &str) -> Option<SocketAddr> {
    let separator = text.chars().next()?;
    let mut fields = text.split(separator).skip(2);
    let ip: IpAddr = fields.next()?.parse().ok()?;
    Some(SocketAddr::new(ip, fields.next()?.parse().ok()?))
}

fn facts(meta: &std::fs::Metadata) -> String {
    let modified = stamp(root::modified(meta));
    match meta.is_dir() {
        true => format!("type=dir;modify={modified};"),
        false => format!("type=file;size={};modify={modified};", meta.len()),
    }
}

fn utc(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// `YYYYMMDDHHMMSS`
fn stamp(seconds: i64) -> String {
    let t = utc(seconds);
    let (year, month, day) = t.to_calendar_date();
    format!("{year:04}{:02}{day:02}{:02}{:02}{:02}", u8::from(month), t.hour(), t.minute(), t.second())
}

fn unix_line(item: &Item) -> String {
    let t = utc(root::modified(&item.meta));
    let kind = if item.meta.is_dir() { "drwxr-xr-x" } else { "-rw-r--r--" };
    let month: String = t.month().to_string().chars().take(3).collect();
    let age = OffsetDateTime::now_utc() - t;
    // Like `ls`: the time for recent files, the year for others.
    let when = match age.is_negative() || age.whole_days() > 180 {
        true => format!("{:5}", t.year()),
        false => format!("{:02}:{:02}", t.hour(), t.minute()),
    };
    format!("{kind} 1 ftp ftp {:>12} {month} {:>2} {when} {}", item.meta.len(), t.day(), item.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_through_the_fixed_range_only_when_others_may_connect() {
        assert_eq!(passive_range(Ipv4Addr::LOCALHOST.into()), None);
        assert_eq!(passive_range("::1".parse().unwrap()), None);
        assert_eq!(passive_range(Ipv4Addr::UNSPECIFIED.into()), Some(super::super::FTP_PASSIVE));
        assert_eq!(passive_range("192.168.1.5".parse().unwrap()), Some(super::super::FTP_PASSIVE));
    }

    #[test]
    fn a_file_coming_in_may_take_only_so_long_in_all() {
        let t = tokio::time::Instant::now();
        let s = Duration::from_secs;
        assert_eq!(next_wait(t, t, 0), DATA_WAIT);
        // A byte now and then: each wait shrinks to what is left of the whole.
        assert_eq!(next_wait(t, t + s(29), 1), s(1));
        assert_eq!(next_wait(t, t + s(40), 1), Duration::ZERO);
        // What has come so far earns more time: 20 s for 160 KiB at the slowest.
        assert_eq!(next_wait(t, t + s(40), 20 * 8 * 1024), s(10));
        assert_eq!(next_wait(t, t, u64::MAX), DATA_WAIT);
    }

    #[test]
    fn every_port_of_the_range_is_tried_once_from_anywhere() {
        let order: Vec<u16> = passive_order((50100, 50199), 250).collect();
        assert_eq!(order.len(), 100);
        assert_eq!(order.first(), Some(&50150));
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (50100..=50199).collect::<Vec<_>>());
        assert_eq!(passive_order((7, 7), u16::MAX).collect::<Vec<_>>(), vec![7]);
    }
}
