// SPDX-License-Identifier: GPL-3.0-only
//! The vault's binding and file checks on Linux (ADR 0020 D1, D4, D5). Nothing here needs `unsafe`: the effective
//! user comes from `/proc`, the home folder from the user database (`getent`), and the binding from
//! `systemd-creds --user` or the Secret Service.
//!
//! Another Unix has neither `/proc` nor `getent`: there the C library says who the user is and where their home is
//! (`unix_group`). macOS keeps its own folders, computer id, memory and binding in `macos`, and borrows the
//! account, the file checks and the helpers that run programs from here.
#![cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "macOS binds the vault with its keychain (macos.rs)")
)]

use crate::binding::{BindingError, BindingKind, UserBinding};
use crate::files::Access;
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The effective user id, as the kernel says: never `$USER` or `$HOME`, which `sudo` may keep.
#[cfg(target_os = "linux")]
pub(crate) fn uid() -> io::Result<u32> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| io::Error::other("the effective user can't be read"))
}

/// The effective user id, as the C library says.
#[cfg(not(target_os = "linux"))]
#[allow(clippy::unnecessary_wraps, reason = "as on Linux, where reading it can fail")]
pub(crate) fn uid() -> io::Result<u32> {
    Ok(crate::unix_group::effective_uid())
}

pub(crate) fn account() -> io::Result<String> {
    uid().map(|u| u.to_string())
}

/// This computer's id, as systemd keeps it.
#[cfg(not(target_os = "macos"))]
pub(crate) fn machine() -> Result<String, BindingError> {
    for place in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(id) = std::fs::read_to_string(place) {
            let id = id.trim().to_ascii_lowercase();
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(id);
            }
        }
    }
    // Some containers have none. The binding is this account's on this computer already; the tag only can't
    // tell two such computers apart, and an id that turns up later asks for the recovery code once.
    Ok(NO_MACHINE_ID.into())
}

/// The id of a computer that doesn't say which it is.
pub(crate) const NO_MACHINE_ID: &str = "no-machine-id";

/// This Mac's hardware id.
#[cfg(target_os = "macos")]
pub(crate) fn machine() -> Result<String, BindingError> {
    crate::macos::machine()
}

/// The home folder of the effective user, from the user database (`getpwuid(geteuid())` through `getent`, which
/// asks the same sources the C library would), never from `$HOME`.
#[cfg(target_os = "linux")]
pub(crate) fn home() -> io::Result<PathBuf> {
    let uid = uid()?;
    let line = tool("getent")
        .and_then(|getent| run(&getent, &["passwd", &uid.to_string()], b"", QUICK).ok())
        .map(|o| String::from_utf8_lossy(&o).into_owned())
        .or_else(|| {
            // Without getent, the local file: name:x:uid:gid:gecos:home:shell.
            let all = std::fs::read_to_string("/etc/passwd").ok()?;
            all.lines().find(|l| l.split(':').nth(2) == Some(uid.to_string().as_str())).map(String::from)
        })
        .ok_or_else(|| io::Error::other("this account isn't in the user database"))?;
    let fields: Vec<&str> = line.trim_end().split(':').collect();
    let home =
        fields.get(5).filter(|h| h.starts_with('/')).ok_or_else(|| io::Error::other("no home folder"))?;
    if fields.get(2) != Some(&uid.to_string().as_str()) {
        return Err(io::Error::other("the user database answered for someone else"));
    }
    Ok(PathBuf::from(home))
}

/// The home folder of the effective user, from the user database (`getpwuid_r`), never from `$HOME`.
#[cfg(not(target_os = "linux"))]
pub(crate) fn home() -> io::Result<PathBuf> {
    crate::unix_group::home_of(uid()?)
}

/// `$XDG_DATA_HOME/shellglow`, when it is inside this user's home, else `~/.local/share/shellglow`.
#[cfg(not(target_os = "macos"))]
pub(crate) fn vault_folder() -> io::Result<PathBuf> {
    let home = home()?;
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute() && !d.components().any(|c| c.as_os_str() == "..") && inside(d, &home))
        .unwrap_or_else(|| home.join(".local").join("share"));
    Ok(data.join("shellglow"))
}

/// `~/.cache/shellglow/claims`. Never from `$XDG_RUNTIME_DIR` or `$XDG_CACHE_HOME`, which a service or a `sudo`
/// shell of the same account may not have.
#[cfg(not(target_os = "macos"))]
pub(crate) fn claims_folder() -> io::Result<PathBuf> {
    Ok(home()?.join(".cache").join("shellglow").join("claims"))
}

/// Whether `dir` is inside `home` once links are followed (a home reached through /var/home, say): a link inside
/// home that leads out of it doesn't count. What doesn't exist yet is judged by the deepest part that does.
fn inside(dir: &Path, home: &Path) -> bool {
    let real_home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    let mut existing = dir;
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            let real = rest.iter().rev().fold(real, |p: PathBuf, part| p.join(part));
            return real.starts_with(&real_home);
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                existing = parent;
            }
            // Nothing of it exists, not even `/`: as written.
            _ => return dir.starts_with(home),
        }
    }
}

/// What this process may use: the computer's memory, or less where its control group is limited (a container).
#[cfg(not(target_os = "macos"))]
pub(crate) fn memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: u64 = info
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    let total = kib.checked_mul(1024)?;
    Some(cgroup_limit().map_or(total, |limit| limit.min(total)))
}

/// The smallest `memory.max` of this process's control group and those above it (cgroup v2), when one is set.
#[cfg(not(target_os = "macos"))]
fn cgroup_limit() -> Option<u64> {
    let own = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let path = own.lines().find_map(|l| l.strip_prefix("0::"))?;
    let root = Path::new("/sys/fs/cgroup");
    let mut at = Some(root.join(path.trim().trim_start_matches('/')));
    let mut least: Option<u64> = None;
    while let Some(dir) = at {
        if !dir.starts_with(root) {
            break;
        }
        if let Some(n) =
            std::fs::read_to_string(dir.join("memory.max")).ok().and_then(|t| t.trim().parse().ok())
        {
            least = Some(least.map_or(n, |l: u64| l.min(n)));
        }
        at = dir.parent().map(Path::to_path_buf);
    }
    least
}

pub(crate) fn access(path: &Path) -> io::Result<Access> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || meta.uid() != uid()? {
        return Ok(Access::NotMine);
    }
    Ok(if meta.mode() & 0o077 == 0 { Access::Private } else { Access::Wider })
}

pub(crate) fn make_private(path: &Path, folder: bool) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(if folder { 0o700 } else { 0o600 }))
}

/// Where the system keeps a program, never found through `PATH`, which whoever started Shellglow chose.
pub(crate) fn tool(name: &str) -> Option<String> {
    let paths: Vec<std::path::PathBuf> =
        ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/run/current-system/sw/bin"]
            .iter()
            .map(|d| Path::new(d).join(name))
            .collect();
    // In a Flatpak, the computer's, at the same paths (ADR 0017, item 10).
    crate::host::first_program(&paths).map(|p| p.to_string_lossy().into_owned())
}

/// Questions that answer at once.
pub(crate) const QUICK: Duration = Duration::from_secs(5);

/// Runs a program with `input` on its standard input and gives what it wrote, within `limit`. A program that
/// ran and said no gives `OtherAccount`; each caller says what that means for it.
pub(crate) fn run(
    program: &str,
    args: &[&str],
    input: &[u8],
    limit: Duration,
) -> Result<Zeroizing<Vec<u8>>, BindingError> {
    let mut command = Command::new(program);
    command.args(args);
    // In a Flatpak, started on the computer outside it (ADR 0017, item 10).
    let mut command =
        crate::host::outside_of(&command).map_err(|_| BindingError::Unavailable)?.unwrap_or(command);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| BindingError::Unavailable)?;
    let mut stdin = child.stdin.take().ok_or(BindingError::Unavailable)?;
    let input = Zeroizing::new(input.to_vec());
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let mut stdout = child.stdout.take().ok_or(BindingError::Unavailable)?;
    let reader = std::thread::spawn(move || {
        // Room enough from the start: a buffer that grows leaves unwiped copies behind.
        let mut out = Zeroizing::new(Vec::with_capacity(64 * 1024));
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(BindingError::System(format!("{program} didn't answer in time")));
            }
        }
    };
    let _ = writer.join();
    let out = reader.join().map_err(|_| BindingError::System(format!("{program}'s answer was lost")))?;
    if !status.success() {
        return Err(BindingError::OtherAccount);
    }
    Ok(out)
}

/// What the desktop portal says in these groups of its settings, as `busctl` prints it. None without a desktop
/// portal, a session bus or systemd's `busctl`.
#[cfg(target_os = "linux")]
pub(crate) fn desktop_settings(groups: &[&str]) -> Option<String> {
    let many = groups.len().to_string();
    let mut args = vec![
        "--user",
        "--timeout=2",
        "call",
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        "ReadAll",
        "as",
        &many,
    ];
    args.extend(groups);
    let said = run(&tool("busctl")?, &args, b"", QUICK).ok()?;
    Some(String::from_utf8_lossy(&said).into_owned())
}

/// Whether the desktop portal picks files here. Waits for a program: never on the thread that draws.
#[cfg(target_os = "linux")]
#[must_use]
pub fn portal_picks_files() -> bool {
    let args = [
        "--user",
        "--timeout=2",
        "get-property",
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
        "version",
    ];
    tool("busctl").is_some_and(|busctl| run(&busctl, &args, b"", QUICK).is_ok())
}

/// The name a credential is sealed under: part of what it is bound to.
const CREDENTIAL: &str = "--name=shellglow-vault-binding";
/// The TPM can take a few seconds.
const SLOW: Duration = Duration::from_secs(30);

/// `systemd-creds --user`: sealed for this user with the host key and the TPM where there is one.
pub struct SystemdCreds;

impl SystemdCreds {
    /// Whether this computer's systemd is 256 or later and `--user` works for this account.
    #[must_use]
    pub fn works() -> bool {
        let Some(program) = tool("systemd-creds") else { return false };
        let Ok(out) = run(&program, &["--version"], b"", QUICK) else { return false };
        let version = String::from_utf8_lossy(&out)
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.split(['.', '~', '-']).next().and_then(|n| n.parse::<u32>().ok()))
            .unwrap_or(0);
        version >= 256 && Self::round_trip()
    }

    /// Whether `--user` seals and opens again for this account right now.
    fn round_trip() -> bool {
        let Ok(probe) = getrandom::u64() else { return false };
        let probe = probe.to_le_bytes();
        Self::call("encrypt", &probe)
            .and_then(|s| Self::call("decrypt", &s))
            .is_ok_and(|back| back.as_slice() == probe)
    }

    fn call(what: &str, input: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError> {
        let program = tool("systemd-creds").ok_or(BindingError::Unavailable)?;
        run(&program, &["--user", CREDENTIAL, what, "-", "-"], input, SLOW)
    }
}

impl UserBinding for SystemdCreds {
    fn kind(&self) -> BindingKind {
        BindingKind::SystemdCreds
    }
    fn account(&self) -> Result<String, BindingError> {
        account().map_err(|e| BindingError::System(e.to_string()))
    }
    fn machine(&self) -> Result<String, BindingError> {
        machine()
    }
    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, BindingError> {
        let out = Self::call("encrypt", secret)
            .map_err(|e| if e == BindingError::OtherAccount { BindingError::Unavailable } else { e })?;
        Ok(out.to_vec())
    }
    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError> {
        match Self::call("decrypt", sealed) {
            // Refused: another account's credential only if this account's own still opens. Otherwise the
            // service isn't working right now, which mustn't look like someone else's vault (ADR 0020 D5).
            Err(BindingError::OtherAccount) if !Self::round_trip() => {
                Err(BindingError::System("systemd-creds isn't working for this account right now".into()))
            }
            Err(BindingError::Unavailable) => {
                Err(BindingError::System("systemd-creds can't be started".into()))
            }
            other => other,
        }
    }
}

const SERVICE: &str = "Shellglow vault binding";
const SECRET_SERVICE_MARK: &[u8] = b"secret-service:";

/// An item in the user's login keyring. Sealed, it is only the item's name.
pub struct SecretService;

/// Asks the login keyring (or keychain) on a thread of its own, so a provider that hangs (or a prompt nobody
/// answers) can't keep the vault's checks waiting for ever: at most `limit`.
pub(crate) fn keyring_within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> Result<T, BindingError> + Send + 'static,
) -> Result<T, BindingError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(limit)
        .unwrap_or_else(|_| Err(BindingError::Keyring("the login keyring didn't answer in time".into())))
}

fn keyring_said(e: &keyring::Error) -> BindingError {
    match e {
        keyring::Error::NoEntry => BindingError::OtherAccount,
        keyring::Error::NoStorageAccess(_) => BindingError::Keyring("the login keyring is locked".into()),
        // The Secret Service isn't running: that blocks for now, it never means another account.
        keyring::Error::PlatformFailure(_) => BindingError::Keyring("the login keyring isn't running".into()),
        _ => BindingError::Keyring("the login keyring didn't answer as expected".into()),
    }
}

impl UserBinding for SecretService {
    fn kind(&self) -> BindingKind {
        BindingKind::SecretService
    }
    fn account(&self) -> Result<String, BindingError> {
        account().map_err(|e| BindingError::System(e.to_string()))
    }
    fn machine(&self) -> Result<String, BindingError> {
        machine()
    }
    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, BindingError> {
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|_| BindingError::System("no random numbers available".into()))?;
        let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let secret = Zeroizing::new(secret.to_vec());
        let item = name.clone();
        keyring_within(SLOW, move || {
            let entry = keyring::Entry::new(SERVICE, &item).map_err(|e| keyring_said(&e))?;
            entry.set_secret(&secret).map_err(|e| match e {
                // No Secret Service at all: this computer has no way to tie a new vault to the account, which
                // policy may allow (ADR 0020 D4). Opening one keeps treating it as a passing failure.
                keyring::Error::PlatformFailure(_) => BindingError::Unavailable,
                e => keyring_said(&e),
            })
        })?;
        let mut sealed = SECRET_SERVICE_MARK.to_vec();
        sealed.extend_from_slice(name.as_bytes());
        Ok(sealed)
    }
    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BindingError> {
        let name = item_name(sealed)?;
        keyring_within(SLOW, move || {
            let entry = keyring::Entry::new(SERVICE, &name).map_err(|e| keyring_said(&e))?;
            entry.get_secret().map(Zeroizing::new).map_err(|e| keyring_said(&e))
        })
    }
    fn forget(&self, sealed: &[u8]) -> Result<(), BindingError> {
        let name = item_name(sealed)?;
        keyring_within(SLOW, move || {
            let entry = keyring::Entry::new(SERVICE, &name).map_err(|e| keyring_said(&e))?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(keyring_said(&e)),
            }
        })
    }
}

/// The keyring item a sealed binding names; anything else isn't one of ours.
fn item_name(sealed: &[u8]) -> Result<String, BindingError> {
    let name = sealed.strip_prefix(SECRET_SERVICE_MARK).ok_or(BindingError::OtherAccount)?;
    let name = std::str::from_utf8(name).map_err(|_| BindingError::OtherAccount)?;
    if name.len() != 32 || !name.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(BindingError::OtherAccount);
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // Tests: a failure is the finding.
    use super::*;

    /// Whether this run is asked to use the real thing (`tests/linux-binding/run.sh`): it needs a login keyring or
    /// a systemd that an ordinary test run doesn't have. Once asked for, a binding that doesn't work is a failure.
    fn asked_for(binding: &str) -> bool {
        std::env::var("SHELLGLOW_TEST_BINDING").is_ok_and(|b| b == binding)
    }

    fn made_up_secret() -> [u8; 32] {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).unwrap();
        secret
    }

    #[test]
    fn systemd_creds_open_what_they_sealed_for_this_account_only() {
        if !asked_for("systemd-creds") {
            return;
        }
        assert!(SystemdCreds::works());
        // What another account sealed here before, when the script runs this for the second one.
        let from_other = std::env::var_os("SHELLGLOW_TEST_BINDING_SEALED").map(std::path::PathBuf::from);
        if let Some(sealed) = from_other.as_ref().and_then(|p| std::fs::read(p).ok()) {
            assert_eq!(SystemdCreds.open(&sealed).unwrap_err(), BindingError::OtherAccount);
            return;
        }
        let secret = made_up_secret();
        let sealed = SystemdCreds.seal(&secret).unwrap();
        assert!(!sealed.windows(secret.len()).any(|w| w == secret));
        assert_eq!(SystemdCreds.open(&sealed).unwrap().as_slice(), secret);
        assert_ne!(SystemdCreds.seal(&secret).unwrap(), sealed);
        assert!(SystemdCreds.open(b"not a credential").is_err());
        if let Some(path) = from_other {
            std::fs::write(path, sealed).unwrap();
        }
    }

    #[test]
    fn the_login_keyring_opens_what_it_sealed_until_it_is_forgotten() {
        if !asked_for("secret-service") {
            return;
        }
        let secret = made_up_secret();
        let sealed = SecretService.seal(&secret).unwrap();
        assert!(!sealed.windows(secret.len()).any(|w| w == secret), "only the item's name is kept");
        assert_eq!(SecretService.open(&sealed).unwrap().as_slice(), secret);
        let other = SecretService.seal(&made_up_secret()).unwrap();
        assert_eq!(SecretService.open(&sealed).unwrap().as_slice(), secret, "each vault has its own");
        SecretService.forget(&sealed).unwrap();
        assert_eq!(SecretService.open(&sealed).unwrap_err(), BindingError::OtherAccount);
        SecretService.forget(&sealed).unwrap();
        SecretService.forget(&other).unwrap();
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn every_process_of_the_account_holds_its_destinations_in_one_place() {
        assert_eq!(claims_folder().unwrap(), home().unwrap().join(".cache/shellglow/claims"));
    }

    #[test]
    fn a_data_folder_counts_as_inside_home_only_where_its_links_lead() {
        let base = std::env::temp_dir().join(format!("shellglow-inside-{}", std::process::id()));
        let home = base.join("home");
        let outside = base.join("elsewhere");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, home.join("link")).unwrap();
        std::os::unix::fs::symlink(&home, base.join("home-link")).unwrap();
        assert!(inside(&home.join("data"), &home), "not made yet, inside");
        assert!(inside(&home.join("data/deeper"), &home));
        assert!(!inside(&home.join("link"), &home), "a link inside home that leads out of it");
        assert!(!inside(&home.join("link/data"), &home), "and what would be made through it");
        assert!(!inside(&outside, &home));
        assert!(inside(&base.join("home-link/data"), &home), "home reached through a link");
        assert!(inside(&home.join("data"), &base.join("home-link")));
        let _ = std::fs::remove_dir_all(&base);
    }
}
