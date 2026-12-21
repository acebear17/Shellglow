// SPDX-License-Identifier: GPL-3.0-only
//! Where the running app listens for assistants on this computer: a named pipe on Windows, a socket file on
//! Linux. Whoever connects first has to show the token of this run.

use crate::private::{self, Door};
use crate::server;
use shellglow_core::access::{Gate, programs};
use shellglow_core::words;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

/// The first words of a connection. Then each side shows that it has the token without saying it: first the
/// app, so an assistant never talks to a program that only took its place, then the bridge.
pub(crate) const HELLO: &str = "shellglow-mcp 1 ";
pub(crate) const OK: &str = "ok";
pub(crate) const NO: &str = "no ";
pub(crate) const MAX_HELLO: usize = 512;
pub(crate) const YES: &str = "yes ";
const HELLO_TIME: Duration = Duration::from_secs(5);
const MAX_ASSISTANTS: usize = 8;
/// Connections that haven't shown who they are yet.
const MAX_STRANGERS: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    #[error("{}", words::say("Shellglow is already running"))]
    InUse,
    #[error("{}", words::fill("AI access can't listen: {}", &[&.0.to_string()]))]
    Io(#[from] io::Error),
}

/// The listening endpoint. Dropping it stops listening and ends every conversation.
pub struct Endpoint {
    address: String,
    token: Arc<Zeroizing<String>>,
    profile: PathBuf,
    task: JoinHandle<()>,
}

/// The usual address for this person and profile.
pub fn default_address(profile: &Path) -> io::Result<String> {
    #[cfg(windows)]
    {
        let _ = profile;
        // New each time: nobody can take the name before us.
        Ok(format!(r"\\.\pipe\shellglow-mcp-{}", *private::new_token()?))
    }
    #[cfg(not(windows))]
    {
        let name = socket_name(profile);
        // In a Flatpak, the app's own runtime folder, which the bridge's instance sees too (ADR 0017, item 11).
        let folder = shellglow_osbind::host::shared_runtime()
            .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()));
        let mut path = folder.unwrap_or_else(|| profile.to_path_buf()).join(&name);
        // A socket's path holds about 100 bytes on macOS, which the profile folder in Application Support can pass
        // with a long account name. Only then the account's own temporary folder (under /var/folders, which only it
        // may enter) is used: macOS clears what is left there for days, so it isn't the usual place. Another
        // TMPDIR, such as the shared /tmp, isn't used.
        if cfg!(target_os = "macos") && path.as_os_str().len() > 100 {
            let own = std::env::var_os("TMPDIR").map(PathBuf::from).filter(|p| {
                (p.starts_with("/var/folders") || p.starts_with("/private/var/folders"))
                    && !p.components().any(|c| c == std::path::Component::ParentDir)
            });
            if let Some(own) = own {
                path = own.join(&name);
            }
        }
        Ok(path.to_string_lossy().into_owned())
    }
}

/// One name for each profile, so two runs of the app with different profiles each have their own socket. The
/// bridge finds it in the profile's `mcp.json`.
// Windows uses a pipe with a new name each run instead; there only the tests use this.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn socket_name(profile: &Path) -> String {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let whole = std::path::absolute(profile).unwrap_or_else(|_| profile.to_path_buf());
    let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(whole.to_string_lossy().as_bytes()));
    let short: String = hash.chars().take(12).collect();
    format!("shellglow-mcp-{short}.sock")
}

impl Endpoint {
    /// Start listening at the usual address. Call it from inside a Tokio runtime.
    pub async fn start(gate: Arc<Gate>, profile: &Path) -> Result<Self, EndpointError> {
        Self::start_at(gate, profile, &default_address(profile)?).await
    }

    /// Start listening somewhere else.
    pub async fn start_at(gate: Arc<Gate>, profile: &Path, address: &str) -> Result<Self, EndpointError> {
        private::make_folder(profile)?;
        let listener = listen(address).await?;
        let token = Arc::new(private::new_token()?);
        let door = Door { address: address.into(), token: token.to_string() };
        // Only once the address is ours, or it would point at someone else.
        let folder = profile.to_path_buf();
        tokio::task::spawn_blocking(move || private::write(&folder, &door))
            .await
            .map_err(io::Error::other)??;
        let task = tokio::spawn(accept(listener, gate, token.clone()));
        Ok(Self { address: address.into(), token, profile: profile.into(), task })
    }

    pub fn address(&self) -> &str {
        &self.address
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.task.abort();
        private::remove(&self.profile, &self.token);
        #[cfg(not(windows))]
        let _ = private::forget(Path::new(&self.address));
    }
}

/// Read one short line without taking anything that follows it.
pub(crate) async fn read_line<R: AsyncRead + Unpin>(from: &mut R) -> io::Result<String> {
    // Room for the longest at once: growing would leave copies of the key behind.
    let mut line = Vec::with_capacity(MAX_HELLO);
    loop {
        match from.read_u8().await? {
            b'\n' => break,
            _ if line.len() >= MAX_HELLO => return Err(io::ErrorKind::InvalidData.into()),
            b => line.push(b),
        }
    }
    String::from_utf8(line).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Check who is there, then hand over to the server.
async fn welcome<S>(
    mut stream: S,
    gate: Arc<Gate>,
    token: Arc<Zeroizing<String>>,
    place: OwnedSemaphorePermit,
    room: Arc<Semaphore>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let hello = async {
        let line = read_line(&mut stream).await?;
        let Some(theirs) = line.strip_prefix(HELLO) else { return Ok((false, None)) };
        let ours = private::new_token()?;
        let proof = private::proof(&token, "app", theirs, &ours);
        stream.write_all(format!("{YES}{} {}\n", *ours, *proof).as_bytes()).await?;
        stream.flush().await?;
        // It holds the program's key: wiped when it is let go.
        let answer = Zeroizing::new(read_line(&mut stream).await?);
        // The proof, then the key of the program, when it has one.
        let (proof, key) = answer.split_once(' ').map_or((answer.as_str(), None), |(p, k)| (p, Some(k)));
        let known = private::same(proof, &private::proof(&token, "bridge", theirs, &ours));
        Ok::<_, io::Error>((known, key.map(|k| Zeroizing::new(k.to_string()))))
    };
    let Ok(Ok((known, key))) = tokio::time::timeout(HELLO_TIME, hello).await else { return };
    // A key Shellglow doesn't know is refused: that program was disconnected, or the key was made up.
    // The web's key belongs to its own door and opens nothing here.
    let program = key.as_deref().map(|k| gate.identify(k).filter(|p| p.id != programs::WEB));
    drop(key);
    let unknown_key = matches!(program, Some(None));
    let program = program.flatten();
    drop(place);
    // A place among the assistants only for one that showed who it is: strangers can't take them.
    // Nor can a program policy leaves out, which could use nothing anyway.
    let shut = gate.closed_for(program.as_ref().map(|p| p.id.as_str()));
    let welcome = known && !unknown_key && shut.is_none();
    let seat = if welcome { room.try_acquire_owned().ok() } else { None };
    // The bridge shows these to the person, so they are in the person's language.
    let no = |why: String| format!("{NO}{why}\n");
    let answer = if !known {
        no(words::say("Shellglow doesn't know this connection; start the assistant's connection again"))
    } else if unknown_key {
        no(words::say(
            "this program isn't connected to Shellglow any more; connect it again on the AI access page",
        ))
    } else if let Some(why) = gate.closed() {
        no(words::fill("{}; turn it on in Shellglow's settings", &[&words::say(why)]))
    } else if let Some(why) = shut {
        // Open, but not to this program: there is nothing the person could turn on.
        no(words::say(why))
    } else if seat.is_none() {
        no(words::say("too many assistants are connected"))
    } else {
        format!("{OK}\n")
    };
    let sent = stream.write_all(answer.as_bytes()).await.is_ok() && stream.flush().await.is_ok();
    if sent && seat.is_some() && answer.starts_with(OK) {
        // Seen: the AI access page can say it is connected, not only set up.
        if let Some(p) = &program {
            gate.saw(p);
        }
        server::serve(gate, program, stream).await;
        drop(seat);
    } else {
        // Give the answer time to be read before the connection is gone.
        let _ = tokio::time::timeout(Duration::from_secs(1), stream.read_u8()).await;
    }
}

#[cfg(windows)]
type Listener = (tokio::net::windows::named_pipe::NamedPipeServer, String, shellglow_osbind::PipeAccess);

#[cfg(windows)]
fn pipe(
    only: &shellglow_osbind::PipeAccess,
    address: &str,
    first: bool,
) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    let mut options = tokio::net::windows::named_pipe::ServerOptions::new();
    options.first_pipe_instance(first).reject_remote_clients(true);
    // Only this account may open it (ADR 0018).
    only.create(&options, address)
}

#[cfg(windows)]
async fn listen(address: &str) -> Result<Listener, EndpointError> {
    let only = shellglow_osbind::PipeAccess::new()?;
    match pipe(&only, address, true) {
        Ok(p) => Ok((p, address.to_string(), only)),
        // Someone already has a pipe with this name.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Err(EndpointError::InUse),
        Err(e) => Err(e.into()),
    }
}

#[cfg(windows)]
async fn accept((mut waiting, address, only): Listener, gate: Arc<Gate>, token: Arc<Zeroizing<String>>) {
    let room = Arc::new(Semaphore::new(MAX_ASSISTANTS));
    let door = Arc::new(Semaphore::new(MAX_STRANGERS));
    let mut talks = tokio::task::JoinSet::new();
    loop {
        let Ok(place) = door.clone().acquire_owned().await else { return };
        let connected = waiting.connect().await.is_ok();
        // The next one is made before this one is let go, so the name is never free. One that went wrong,
        // such as a caller that left at once, is replaced the same way: listening goes on.
        let next = match pipe(&only, &address, false) {
            Ok(next) => next,
            Err(_) => {
                drop(place);
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let stream = std::mem::replace(&mut waiting, next);
        if connected {
            talks.spawn(welcome(stream, gate.clone(), token.clone(), place, room.clone()));
        } else {
            drop(place);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        while talks.try_join_next().is_some() {}
    }
}

#[cfg(not(windows))]
type Listener = tokio::net::UnixListener;

#[cfg(not(windows))]
async fn listen(address: &str) -> Result<Listener, EndpointError> {
    use std::os::unix::fs::PermissionsExt;
    let path = Path::new(address);
    if tokio::net::UnixStream::connect(path).await.is_ok() {
        return Err(EndpointError::InUse);
    }
    // Nobody answers: it was left behind.
    private::forget(path)?;
    let listener = tokio::net::UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

#[cfg(not(windows))]
async fn accept(listener: Listener, gate: Arc<Gate>, token: Arc<Zeroizing<String>>) {
    let room = Arc::new(Semaphore::new(MAX_ASSISTANTS));
    let door = Arc::new(Semaphore::new(MAX_STRANGERS));
    let mut talks = tokio::task::JoinSet::new();
    loop {
        let Ok(place) = door.clone().acquire_owned().await else { return };
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        talks.spawn(welcome(stream, gate.clone(), token.clone(), place, room.clone()));
        while talks.try_join_next().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::socket_name;
    use std::path::Path;

    #[test]
    fn each_profile_has_its_own_socket() {
        let (a, b) = (Path::new("/home/ana/.shellglow"), Path::new("/home/ana/other-profile"));
        assert_ne!(socket_name(a), socket_name(b));
        assert_eq!(socket_name(a), socket_name(a));
        assert!(socket_name(a).starts_with("shellglow-mcp-") && socket_name(a).ends_with(".sock"));
        // Short enough for any folder a socket can be in.
        assert!(socket_name(a).len() < 40);
    }
}
