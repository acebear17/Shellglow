// SPDX-License-Identifier: GPL-3.0-only
//! Connects an assistant, which speaks over standard input and output, to the running app.

use crate::endpoint::{HELLO, NO, OK, YES, read_line};
use crate::private;
use serde_json::{Value, json};
use shellglow_core::words;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error(
        "{}",
        words::say("Shellglow isn't running, or AI access isn't set up. Start Shellglow and try again.")
    )]
    NotRunning,
    /// The app answered no, for this reason.
    #[error("{}", words::fill("Shellglow said no: {}.", &[.0]))]
    Refused(String),
    #[error("{}", words::fill("the connection to Shellglow broke: {}", &[&.0.to_string()]))]
    Io(#[from] std::io::Error),
}

const STRANGER: &str = "what answered isn't this Shellglow; start the assistant's connection again";
const ANSWER_TIME: Duration = Duration::from_secs(5);

/// A connection to the running app.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// Whether a key can be sent as it is: only the letters a key is made of.
fn sendable(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Find the running app, connect and show the token, and the key of this program when it has one.
pub async fn connect(profile: &Path, key: Option<&str>) -> Result<Box<dyn Stream>, BridgeError> {
    let key = match key {
        Some(k) if !sendable(k) => {
            return Err(BridgeError::Refused(words::say("this program's key isn't valid")));
        }
        k => k,
    };
    let door = private::read(profile).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => BridgeError::NotRunning,
        _ => BridgeError::Io(e),
    })?;
    let mut stream = open(&door.address).await?;
    let ours = private::new_token()?;
    let talk = async {
        stream.write_all(format!("{HELLO}{}\n", *ours).as_bytes()).await?;
        stream.flush().await?;
        let line = read_line(&mut stream).await?;
        let known = line.strip_prefix(YES).and_then(|l| l.split_once(' ')).filter(|(theirs, proof)| {
            private::same(proof, &private::proof(&door.token, "app", &ours, theirs))
        });
        // Something else listens there: it gets nothing that could be used against the app.
        let Some((theirs, _)) = known else { return Ok(format!("{NO}{}", words::say(STRANGER))) };
        let answer = private::proof(&door.token, "bridge", &ours, theirs);
        // It holds the program's key: wiped when it is let go.
        let line = Zeroizing::new(match key {
            Some(k) => format!("{} {k}\n", *answer),
            None => format!("{}\n", *answer),
        });
        stream.write_all(line.as_bytes()).await?;
        stream.flush().await?;
        read_line(&mut stream).await
    };
    let answer = match tokio::time::timeout(ANSWER_TIME, talk).await {
        Ok(a) => a?,
        Err(_) => return Err(BridgeError::Refused(words::say("it didn't answer in time"))),
    };
    match answer.strip_prefix(NO) {
        Some(why) => Err(BridgeError::Refused(why.trim().into())),
        None if answer == OK => Ok(stream),
        None => Err(BridgeError::Refused(words::say("it answered something unexpected"))),
    }
}

#[cfg(windows)]
async fn open(address: &str) -> Result<Box<dyn Stream>, BridgeError> {
    const BUSY: i32 = 231;
    // Only ever a pipe on this computer.
    if !address.starts_with(r"\\.\pipe\") {
        return Err(BridgeError::NotRunning);
    }
    for _ in 0..40 {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(address) {
            Ok(p) => return Ok(Box::new(p)),
            Err(e) if e.raw_os_error() == Some(BUSY) => tokio::time::sleep(Duration::from_millis(50)).await,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(BridgeError::NotRunning),
            Err(e) => return Err(e.into()),
        }
    }
    Err(BridgeError::Refused(words::say("too many assistants are connected")))
}

#[cfg(not(windows))]
async fn open(address: &str) -> Result<Box<dyn Stream>, BridgeError> {
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    match tokio::net::UnixStream::connect(address).await {
        Ok(s) => Ok(Box::new(s)),
        Err(e) if matches!(e.kind(), NotFound | ConnectionRefused) => Err(BridgeError::NotRunning),
        Err(e) => Err(e.into()),
    }
}

/// Pass messages both ways until either side ends. When the app can't be reached, the assistant's first
/// question is answered with the reason.
pub async fn run<R, W>(profile: &Path, key: Option<&str>, input: R, mut output: W) -> Result<(), BridgeError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut input = BufReader::new(input);
    let stream = match connect(profile, key).await {
        Ok(s) => s,
        Err(e) => {
            explain(&mut input, &mut output, &e).await;
            return Err(e);
        }
    };
    let (mut from_app, mut to_app) = tokio::io::split(stream);
    {
        let up = async {
            let done = tokio::io::copy(&mut input, &mut to_app).await;
            let _ = to_app.shutdown().await;
            done
        };
        let down = tokio::io::copy(&mut from_app, &mut output);
        tokio::pin!(up, down);
        tokio::select! {
            // The app ended the conversation.
            done = &mut down => { ended(done)?; }
            // The assistant has nothing more to say; answers may still be on their way.
            done = &mut up => {
                ended(done)?;
                if let Ok(done) = tokio::time::timeout(Duration::from_secs(2), down).await {
                    ended(done)?;
                }
            }
        }
    }
    output.flush().await?;
    Ok(())
}

/// The other side going away is a normal end.
fn ended(done: std::io::Result<u64>) -> std::io::Result<()> {
    use std::io::ErrorKind::{BrokenPipe, ConnectionReset, UnexpectedEof};
    match done {
        Err(e) if !matches!(e.kind(), BrokenPipe | ConnectionReset | UnexpectedEof) => Err(e),
        _ => Ok(()),
    }
}

/// Answer the first question with an error, so the assistant can show it.
async fn explain<R, W>(input: &mut BufReader<R>, output: &mut W, why: &BridgeError)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut line = Vec::new();
    let mut limited = input.take(1 << 20);
    let read = tokio::time::timeout(Duration::from_secs(2), limited.read_until(b'\n', &mut line)).await;
    if !matches!(read, Ok(Ok(n)) if n > 0) {
        return;
    }
    let id = serde_json::from_slice::<Value>(&line).ok().and_then(|v| v.get("id").cloned());
    let Some(id) = id.filter(|id| id.is_string() || id.is_number()) else { return };
    let answer =
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": why.to_string() } });
    let _ = output.write_all(format!("{answer}\n").as_bytes()).await;
    let _ = output.flush().await;
}
