// SPDX-License-Identifier: GPL-3.0-only
//! The file that tells the bridge where the running app listens, readable only by its owner. Its token opens
//! nothing but that one run of the app, and no server.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

/// Takes the same time wherever the difference is.
pub(crate) use shellglow_core::access::programs::same;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Door {
    pub address: String,
    pub token: String,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

/// A token nobody can guess, wiped when it is let go.
pub(crate) fn new_token() -> io::Result<Zeroizing<String>> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *bytes).map_err(|_| io::Error::other("no random numbers available"))?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(*bytes)))
}

/// Shows that this side has the token: only for these two numbers, each picked by one side for this
/// connection alone.
pub(crate) fn proof(token: &str, who: &str, theirs: &str, ours: &str) -> Zeroizing<String> {
    let text = Zeroizing::new(format!("{token}\n{who}\n{theirs}\n{ours}"));
    Zeroizing::new(URL_SAFE_NO_PAD.encode(Sha256::digest(text.as_bytes())))
}

pub(crate) fn path(profile: &Path) -> PathBuf {
    profile.join("mcp.json")
}

/// Write the file. Others are shut out before anything is in it.
pub(crate) fn write(profile: &Path, door: &Door) -> io::Result<()> {
    make_folder(profile)?;
    let path = path(profile);
    forget(&path)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    #[cfg(windows)]
    owner_only(&path)?;
    let text = Zeroizing::new(serde_json::to_string(door)?);
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

pub(crate) fn read(profile: &Path) -> io::Result<Door> {
    let path = path(profile);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let file = std::fs::metadata(&path)?;
        if file.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                shellglow_core::words::say("other people on this computer can read the token file"),
            ));
        }
        // A file someone else put there could lead the bridge, and the program's key, to their own listener.
        if file.uid() != std::fs::metadata(profile)?.uid() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                shellglow_core::words::say("the token file belongs to someone else on this computer"),
            ));
        }
    }
    let text = Zeroizing::new(std::fs::read_to_string(path)?);
    Ok(serde_json::from_str(&text)?)
}

/// Remove the file if it is still ours; another run of the app may have replaced it.
pub(crate) fn remove(profile: &Path, token: &str) {
    if read(profile).is_ok_and(|d| same(&d.token, token)) {
        let _ = forget(&path(profile));
    }
}

pub(crate) fn forget(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub(crate) fn make_folder(folder: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)
}

/// Leave only the owner's entry in the file's access list, using Windows' own programs.
#[cfg(windows)]
fn owner_only(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let program = |name: &str| {
        let mut c = Command::new(system.join("System32").join(name));
        c.creation_flags(NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null());
        c
    };
    let failed = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            shellglow_core::words::say("the token file couldn't be made private"),
        )
    };
    let who = program("whoami.exe").args(["/user", "/fo", "csv", "/nh"]).output()?;
    let who = String::from_utf8_lossy(&who.stdout).into_owned();
    let sid = who
        .rsplit(',')
        .next()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| s.starts_with("S-1-") && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or_else(failed)?;
    let done = program("icacls.exe")
        .arg(path)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("*{sid}:F"))
        .stdout(Stdio::null())
        .status()?;
    if !done.success() {
        return Err(failed());
    }
    // A program running as an administrator gives what it creates entries for SYSTEM and the Administrators
    // group as well, which aren't inherited, so the step above leaves them: take them away too, unless one is
    // the owner itself.
    for other in [SYSTEM, ADMINISTRATORS].into_iter().filter(|other| *other != sid) {
        let done = program("icacls.exe")
            .arg(path)
            .args(["/remove:g"])
            .arg(format!("*{other}"))
            .stdout(Stdio::null())
            .status()?;
        if !done.success() {
            return Err(failed());
        }
    }
    Ok(())
}

/// The local system account and the local Administrators group.
#[cfg(windows)]
const SYSTEM: &str = "S-1-5-18";
#[cfg(windows)]
const ADMINISTRATORS: &str = "S-1-5-32-544";
