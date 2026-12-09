// SPDX-License-Identifier: GPL-3.0-only
//! Telnet server: a password, then a shell. Only ECHO, SGA and NAWS are negotiated.

use super::{Ctx, LOGIN_DELAY, ShellRequest, within};
use crate::{Error, Result};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use zeroize::Zeroizing;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const NAWS: u8 = 31;

const MAX_LINE: usize = 256;
const MAX_LOGINS: u32 = 3;
const MAX_PENDING: usize = 64 * 1024;
/// Bytes that aren't text (control characters) one line may hold before the client is let go.
const MAX_IGNORED: usize = 1024;
const LOGIN_TIME: Duration = Duration::from_secs(60);
const WRITE_TIME: Duration = Duration::from_secs(30);
/// A signed-in client with nothing going either way for this long is let go.
const IDLE_TIME: Duration = Duration::from_secs(30 * 60);

pub(super) async fn client(stream: TcpStream, peer: SocketAddr, ctx: Ctx) -> Result<()> {
    let (read, mut write) = stream.into_split();
    within(WRITE_TIME, write.write_all(&[IAC, WILL, ECHO, IAC, WILL, SGA, IAC, DO, NAWS])).await?;
    let mut input = Input {
        read,
        parser: Parser::default(),
        pending: Zeroizing::new(Vec::with_capacity(MAX_PENDING + 4096)),
        size: None,
    };
    let signed_in = tokio::time::timeout(LOGIN_TIME, sign_in(&mut input, &mut write, peer, &ctx))
        .await
        .map_err(|_| Error::Connect("took too long to sign in".into()))??;
    if !signed_in {
        return Ok(());
    }
    let Some(shell) = ctx.config.shell.clone() else { return Ok(()) };
    let request = ShellRequest {
        command: None,
        terminal: Some(input.size.unwrap_or((80, 24))),
        term: "xterm".into(),
        folder: ctx.root.path().to_path_buf(),
    };
    let mut io = super::shell::start(shell, request).await?;
    let idle = tokio::time::sleep(IDLE_TIME);
    tokio::pin!(idle);
    loop {
        // What was typed goes on only when the program takes it, while its output keeps flowing: waiting for
        // both in turn could stop them for good.
        tokio::select! {
            () = &mut idle => {
                ctx.client(peer, "let go: nothing happened for 30 minutes");
                break;
            }
            room = io.input.reserve(), if !input.pending.is_empty() => {
                let Ok(room) = room else { break };
                room.send(std::mem::take(&mut *input.pending));
            }
            more = input.fill(&mut write), if input.pending.len() < MAX_PENDING => {
                if !more? {
                    break;
                }
                idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIME);
                if let Some((columns, rows)) = input.size.take() {
                    (io.resize)(columns, rows);
                }
            }
            printed = io.output.recv() => {
                idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIME);
                let Some(printed) = printed else { break };
                let mut escaped = Vec::with_capacity(printed.len());
                for byte in printed {
                    escaped.push(byte);
                    if byte == IAC {
                        escaped.push(IAC);
                    }
                }
                within(WRITE_TIME, write.write_all(&escaped)).await?;
            }
        }
    }
    let _ = write.shutdown().await;
    Ok(())
}

async fn sign_in(input: &mut Input, write: &mut OwnedWriteHalf, peer: SocketAddr, ctx: &Ctx) -> Result<bool> {
    for _ in 0..MAX_LOGINS {
        let user = input.line(write, "login: ", true).await?.to_string();
        let password = crate::secret::Secret::new(input.line(write, "Password: ", false).await?.as_str());
        if ctx.login_ok(peer, &user, password.expose()) {
            ctx.client(peer, format!("signed in as {user}"));
            return Ok(true);
        }
        tokio::time::sleep(LOGIN_DELAY).await;
        ctx.client(peer, "wrong user name or password");
        within(WRITE_TIME, write.write_all(b"Wrong user name or password\r\n")).await?;
    }
    Ok(false)
}

struct Input {
    read: OwnedReadHalf,
    parser: Parser,
    /// Typed, but not used yet.
    pending: Zeroizing<Vec<u8>>,
    /// The window size, when the client just told us.
    size: Option<(u16, u16)>,
}

impl Input {
    /// Read some more; false once the client has closed. Cancel-safe: nothing read gets lost.
    async fn fill(&mut self, write: &mut OwnedWriteHalf) -> Result<bool> {
        let mut buffer = Zeroizing::new([0u8; 4096]);
        let n = self.read.read(&mut buffer[..]).await?;
        let mut reply = Vec::new();
        for &byte in buffer.get(..n).unwrap_or_default() {
            match self.parser.push(byte, &mut reply) {
                Some(Event::Data(byte)) => self.pending.push(byte),
                Some(Event::Size(columns, rows)) => self.size = Some((columns, rows)),
                None => {}
            }
        }
        if !reply.is_empty() {
            within(WRITE_TIME, write.write_all(&reply)).await?;
        }
        Ok(n > 0)
    }

    async fn line(
        &mut self,
        write: &mut OwnedWriteHalf,
        prompt: &str,
        echo: bool,
    ) -> Result<Zeroizing<String>> {
        within(WRITE_TIME, write.write_all(prompt.as_bytes())).await?;
        // May be the password, so it is wiped. It never grows past this.
        let mut line = Zeroizing::new(Vec::with_capacity(MAX_LINE));
        let mut ignored = 0usize;
        loop {
            // Everything waiting is looked at in one go and taken out at once, not a byte at a time.
            let mut used = 0;
            let mut ended = false;
            let mut shown = Vec::new();
            for &byte in self.pending.iter() {
                used += 1;
                match byte {
                    b'\r' | b'\n' => {
                        ended = true;
                        break;
                    }
                    8 | 127 => {
                        if line.pop().is_some() && echo {
                            shown.extend_from_slice(b"\x08 \x08");
                        }
                    }
                    byte if byte >= 32 => {
                        if line.len() >= MAX_LINE {
                            return Err(Error::Protocol("line too long".into()));
                        }
                        line.push(byte);
                        if echo {
                            shown.push(byte);
                        }
                    }
                    _ => {
                        // A line made only of what isn't typed would never end.
                        ignored += 1;
                        if ignored > MAX_IGNORED {
                            return Err(Error::Protocol("only control characters were sent".into()));
                        }
                    }
                }
            }
            self.pending.drain(..used);
            if ended {
                shown.extend_from_slice(b"\r\n");
            }
            if !shown.is_empty() {
                within(WRITE_TIME, write.write_all(&shown)).await?;
            }
            if ended {
                return Ok(Zeroizing::new(String::from_utf8_lossy(&line).into_owned()));
            }
            if !self.fill(write).await? {
                return Err(Error::Cancelled);
            }
        }
    }
}

enum Event {
    Data(u8),
    Size(u16, u16),
}

#[derive(Default)]
enum State {
    #[default]
    Data,
    AfterCr,
    Iac,
    Verb(u8),
    Sub(Vec<u8>),
    SubIac(Vec<u8>),
}

/// Takes the protocol out of the byte stream.
#[derive(Default)]
struct Parser {
    state: State,
}

impl Parser {
    fn push(&mut self, byte: u8, reply: &mut Vec<u8>) -> Option<Event> {
        let (next, event) = match (std::mem::take(&mut self.state), byte) {
            // Enter arrives as CR LF or CR NUL; the second half means nothing.
            (State::AfterCr, b'\n' | 0) => (State::Data, None),
            (State::Data | State::AfterCr, IAC) => (State::Iac, None),
            (State::Data | State::AfterCr, b'\r') => (State::AfterCr, Some(Event::Data(b'\r'))),
            (State::Data | State::AfterCr, byte) => (State::Data, Some(Event::Data(byte))),
            (State::Iac, IAC) => (State::Data, Some(Event::Data(IAC))),
            (State::Iac, SB) => (State::Sub(Vec::new()), None),
            (State::Iac, verb @ (DO | DONT | WILL | WONT)) => (State::Verb(verb), None),
            (State::Iac, _) => (State::Data, None),
            (State::Verb(verb), option) => {
                // Turn down what we don't know; agreeing again to what we offered could loop.
                match (verb, option) {
                    (DO, ECHO | SGA) | (WILL, NAWS | SGA) => {}
                    (DO, _) => reply.extend([IAC, WONT, option]),
                    (WILL, _) => reply.extend([IAC, DONT, option]),
                    _ => {}
                }
                (State::Data, None)
            }
            (State::Sub(data), IAC) => (State::SubIac(data), None),
            (State::SubIac(data), SE) => (State::Data, size(&data)),
            (State::Sub(mut data) | State::SubIac(mut data), byte) => {
                // Longer ones are none we use; keep only as much as a window size needs.
                if data.len() < 16 {
                    data.push(byte);
                }
                (State::Sub(data), None)
            }
        };
        self.state = next;
        event
    }
}

fn size(data: &[u8]) -> Option<Event> {
    match data {
        [NAWS, a, b, c, d] => Some(Event::Size(u16::from_be_bytes([*a, *b]), u16::from_be_bytes([*c, *d]))),
        _ => None,
    }
}
