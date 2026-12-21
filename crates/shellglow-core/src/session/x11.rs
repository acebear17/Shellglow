// SPDX-License-Identifier: GPL-3.0-only
//! Graphical programs over SSH: finds an X server on this computer and guards it with a fresh cookie.

use crate::fs::BoxFuture;
use crate::{Error, Result};
use std::ffi::OsString;
use std::future::Future;
use std::process::Stdio;

/// Where the X server is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub host: String,
    pub number: u16,
    /// A Unix socket, when the display is local to this computer.
    pub socket: Option<String>,
}

/// Read a DISPLAY value. Windows programs listen on 127.0.0.1 and need no variable.
pub fn parse(display: &str) -> Option<Display> {
    let (host, rest) = display.rsplit_once(':')?;
    let number: u16 = rest.split('.').next()?.parse().ok()?;
    let local = host.is_empty() || host == "unix";
    // XQuartz on macOS names its socket in the value itself: /private/tmp/com.apple.launchd.…/org.xquartz:0.
    let named = cfg!(unix) && host.starts_with('/');
    Some(Display {
        host: if local || named { "127.0.0.1".into() } else { host.to_string() },
        number,
        socket: if named {
            Some(display.to_string())
        } else {
            (local && cfg!(unix)).then(|| format!("/tmp/.X11-unix/X{number}"))
        },
    })
}

pub fn from_env() -> Display {
    std::env::var("DISPLAY").ok().and_then(|d| parse(&d)).unwrap_or(Display {
        host: "127.0.0.1".into(),
        number: 0,
        socket: None,
    })
}

/// Whether an X server answers. When none does, the person is shown how to set one up.
pub async fn available(d: &Display) -> bool {
    #[cfg(unix)]
    if let Some(s) = &d.socket {
        return tokio::net::UnixStream::connect(s).await.is_ok();
    }
    let t = std::time::Duration::from_millis(400);
    let Some(port) = port_of(d) else { return false };
    matches!(
        tokio::time::timeout(t, tokio::net::TcpStream::connect((d.host.as_str(), port))).await,
        Ok(Ok(_))
    )
}

/// The port an X server listens on for a display; none for numbers past the last port.
fn port_of(d: &Display) -> Option<u16> {
    6000u16.checked_add(d.number)
}

pub async fn connect(d: &Display) -> Result<super::net::AnyStream> {
    #[cfg(unix)]
    if let Some(s) = &d.socket {
        return Ok(Box::new(tokio::net::UnixStream::connect(s).await?));
    }
    let port = port_of(d).ok_or_else(|| Error::Invalid(format!("display {} has no port", d.number)))?;
    let s = tokio::net::TcpStream::connect((d.host.as_str(), port))
        .await
        .map_err(|e| Error::Connect(format!("no X server is running ({e})")))?;
    Ok(Box::new(s))
}

pub const COOKIE: &str = "MIT-MAGIC-COOKIE-1";

/// A fresh cookie, as hex. The remote side only ever sees this one.
pub fn new_cookie() -> Result<String> {
    let mut b = [0u8; 16];
    // One that can be guessed would guard nothing.
    getrandom::fill(&mut b).map_err(|_| Error::Unsupported("this computer has no random numbers".into()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// The X server's own cookie for a display, from this person's `.Xauthority`; none when it needs none.
pub fn real_cookie(d: &Display) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let file = std::env::var_os("XAUTHORITY")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(dirs::home_dir()?.join(".Xauthority")))?;
    let all = zeroize::Zeroizing::new(std::fs::read(file).ok()?);
    cookie_in(&all, d, this_host().as_deref())
}

/// This computer's name, as `.Xauthority` writes it for its own displays.
fn this_host() -> Option<Vec<u8>> {
    #[cfg(unix)]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .ok();
    #[cfg(not(unix))]
    let name = std::env::var("COMPUTERNAME").ok();
    let name = name?.trim().to_string();
    (!name.is_empty()).then(|| name.into_bytes())
}

/// Families of `.Xauthority` entries.
const FAMILY_INTERNET: u16 = 0;
const FAMILY_INTERNET6: u16 = 6;
const FAMILY_LOCAL: u16 = 256;
const FAMILY_WILD: u16 = 65535;

/// Whether an entry of `family` and `address` is for the computer the display is on. `host` is this
/// computer's name, when known.
fn is_for(d: &Display, family: u16, address: &[u8], host: Option<&[u8]>) -> bool {
    let local = d.socket.is_some() || d.host.eq_ignore_ascii_case("localhost") || d.host == "127.0.0.1";
    let ip: Option<std::net::IpAddr> = match d.host.parse() {
        Ok(ip) => Some(ip),
        Err(_) if local => Some(std::net::Ipv4Addr::LOCALHOST.into()),
        Err(_) => None,
    };
    match family {
        FAMILY_WILD => true,
        FAMILY_LOCAL => local && host.is_none_or(|h| h == address),
        FAMILY_INTERNET => matches!(ip, Some(std::net::IpAddr::V4(v4)) if v4.octets() == address),
        FAMILY_INTERNET6 => matches!(ip, Some(std::net::IpAddr::V6(v6)) if v6.octets() == address),
        _ => false,
    }
}

/// Entries of family, address, display number, kind and data; each but the first with its length before it.
/// The first entry for this display, on this host, with a cookie of our kind counts.
fn cookie_in(all: &[u8], d: &Display, host: Option<&[u8]>) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let number = d.number.to_string();
    entry_where(all, |family, address, n| {
        (n.is_empty() || n == number.as_bytes()) && is_for(d, family, address, host)
    })
}

/// The cookie of a file that holds only the one just made, however xauth wrote its display.
fn only_cookie(all: &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    entry_where(all, |_, _, _| true)
}

/// The data of the first cookie entry that `fits` its family, address and display number.
fn entry_where(all: &[u8], fits: impl Fn(u16, &[u8], &[u8]) -> bool) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let mut rest = all;
    while !rest.is_empty() {
        let family = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]);
        rest = rest.get(2..)?;
        let mut parts: [&[u8]; 4] = [&[]; 4];
        for p in &mut parts {
            let len = usize::from(u16::from_be_bytes([*rest.first()?, *rest.get(1)?]));
            *p = rest.get(2..2 + len)?;
            rest = rest.get(2 + len..)?;
        }
        let [address, n, kind, data] = parts;
        if kind == COOKIE.as_bytes() && fits(family, address, n) {
            return Some(zeroize::Zeroizing::new(data.to_vec()));
        }
    }
    None
}

/// Why untrusted forwarding can't be set up. Nothing is forwarded then: never as trusted instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoUntrusted {
    /// No X server answers on this computer.
    NoServer,
    /// This computer has no xauth program.
    NoXauth,
    /// xauth didn't make a cookie, with what it said: an X server without the SECURITY extension, mostly.
    Failed(String),
}

impl std::fmt::Display for NoUntrusted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let why = "untrusted forwarding can't be set up";
        match self {
            Self::NoServer => write!(f, "{why}: no X server is running on this computer"),
            Self::NoXauth => write!(f, "{why}: this computer has no xauth program"),
            Self::Failed(said) => write!(f, "{why}: xauth made no cookie ({said})"),
        }
    }
}

/// The X side of this computer, injected so tests need neither an X server nor xauth.
pub trait Local: Send + Sync {
    fn display(&self) -> Display;
    /// A cookie the X server treats as untrusted (its SECURITY extension), made now.
    fn untrusted_cookie<'a>(
        &'a self,
        d: &'a Display,
    ) -> BoxFuture<'a, std::result::Result<zeroize::Zeroizing<Vec<u8>>, NoUntrusted>>;
}

/// This computer's own X server and xauth.
pub struct ThisComputer;

impl Local for ThisComputer {
    fn display(&self) -> Display {
        from_env()
    }
    fn untrusted_cookie<'a>(
        &'a self,
        d: &'a Display,
    ) -> BoxFuture<'a, std::result::Result<zeroize::Zeroizing<Vec<u8>>, NoUntrusted>> {
        Box::pin(async move {
            let xauth = find_xauth().ok_or(NoUntrusted::NoXauth)?;
            generate(d, |args| run(xauth, args)).await
        })
    }
}

/// Where xauth is. The Windows X servers bring their own, and don't put it on the PATH. In a Flatpak, the one in
/// the sandbox: the X display there is Flatpak's own (`:99`, with its own authority file), which the computer's
/// xauth doesn't know, and the cookie's file is in the sandbox's temporary folder.
fn find_xauth() -> Option<std::path::PathBuf> {
    if shellglow_osbind::host::sandboxed() {
        return ["/app/bin/xauth", "/usr/bin/xauth"]
            .into_iter()
            .map(std::path::PathBuf::from)
            .find(|p| p.is_file());
    }
    #[cfg(windows)]
    for (root, within) in [("ProgramFiles", r"VcXsrv\xauth.exe"), ("ProgramFiles(x86)", r"Xming\xauth.exe")] {
        let at = std::env::var_os(root).map(|r| std::path::PathBuf::from(r).join(within));
        if let Some(at) = at.filter(|p| p.is_absolute() && p.is_file()) {
            return Some(at);
        }
    }
    crate::secrets::runner::find_program("xauth")
}

/// How long xauth has to answer.
const XAUTH_TIME: std::time::Duration = std::time::Duration::from_secs(10);

async fn run(program: std::path::PathBuf, args: Vec<OsString>) -> std::io::Result<(bool, String)> {
    let mut c = tokio::process::Command::new(program);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    // No console window.
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    let out = tokio::time::timeout(XAUTH_TIME, c.output())
        .await
        .map_err(|_| std::io::Error::other("xauth did not answer"))??;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// A folder only this account can read (the system and administrators aside), taken away with all it holds when
/// dropped, as far as the system lets it: a folder that can't be removed is left, so nothing secret may still be
/// in it by then ([`generate`] removes the cookie's file itself).
struct Private(std::path::PathBuf);
impl Private {
    fn new() -> std::io::Result<Self> {
        let name = new_cookie().map_err(std::io::Error::other)?;
        let at = std::env::temp_dir().join(format!("shellglow-x11-{name}"));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut made = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
        made.create(&at)?;
        // From here on dropping it takes the folder away, also when the next step fails.
        let folder = Self(at);
        // Windows gives a new folder what the temporary folder passes down, which need not be this account's
        // alone: it is made so before anything is written into it.
        #[cfg(windows)]
        shellglow_osbind::make_private(&folder.0, true)?;
        Ok(folder)
    }
}
impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Have xauth make an untrusted cookie for `d`, in a file of its own. The X server forgets it a minute after
/// no program uses it, so each is used as soon as it is made.
async fn generate<F: Future<Output = std::io::Result<(bool, String)>>>(
    d: &Display,
    xauth: impl FnOnce(Vec<OsString>) -> F,
) -> std::result::Result<zeroize::Zeroizing<Vec<u8>>, NoUntrusted> {
    let failed = |e: std::io::Error| NoUntrusted::Failed(last_line(&e.to_string()));
    let folder = Private::new().map_err(failed)?;
    let file = folder.0.join("authority");
    let name = match d.socket {
        Some(_) => format!(":{}", d.number),
        None => format!("{}:{}", d.host, d.number),
    };
    let mut args: Vec<OsString> = vec!["-q".into(), "-f".into(), file.clone().into()];
    args.extend(["generate", &name, COOKIE, "untrusted", "timeout", "60"].map(OsString::from));
    let (ok, said) = xauth(args).await.map_err(failed)?;
    // Only a cookie that xauth both reported and wrote counts: a failure must never leave the person's own,
    // trusted, one to be used.
    let read = std::fs::read(&file).ok().map(zeroize::Zeroizing::new);
    // Read or not, the file goes now, by itself: taking the folder away afterwards is only tidying, and may fail
    // without leaving a cookie behind.
    let gone = forget(&file);
    match (read.and_then(|all| only_cookie(&all)), gone) {
        // A cookie that would stay in a file is never used.
        (Some(_), Err(e)) if ok => Err(failed(e)),
        (Some(cookie), Ok(())) if ok => Ok(cookie),
        _ => Err(NoUntrusted::Failed(last_line(&said))),
    }
}

/// Take the cookie's file away, or empty it when it can't be removed. A file that isn't there is gone already.
fn forget(file: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::fs::write(file, b""),
        _ => Ok(()),
    }
}

/// The last line a program printed, without control characters and no longer than a message should be.
fn last_line(said: &str) -> String {
    let line = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
    line.trim().chars().filter(|c| !c.is_control()).take(200).collect()
}

/// Read a client's first message and swap our made-up cookie for the real one.
/// `None` means more bytes are needed; an error means the cookie was wrong.
pub fn swap_cookie(first: &[u8], fake_hex: &str, real: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
    let Some(head) = first.get(..12) else { return Ok(None) };
    let big = match head.first() {
        Some(b'B') => true,
        Some(b'l') => false,
        _ => return Err(Error::Protocol("not an X11 connection".into())),
    };
    let num = |a: Option<&u8>, b: Option<&u8>| {
        let v = [a.copied().unwrap_or(0), b.copied().unwrap_or(0)];
        usize::from(if big { u16::from_be_bytes(v) } else { u16::from_le_bytes(v) })
    };
    let (nl, dl) = (num(head.get(6), head.get(7)), num(head.get(8), head.get(9)));
    let pad = |n: usize| n.div_ceil(4) * 4;
    let total = 12 + pad(nl) + pad(dl);
    if first.len() < total {
        return Ok(None);
    }
    let name = first.get(12..12 + nl).unwrap_or_default();
    let data = first.get(12 + pad(nl)..12 + pad(nl) + dl).unwrap_or_default();
    let hex: String = data.iter().map(|x| format!("{x:02x}")).collect();
    let same = hex.len() == fake_hex.len()
        && hex.bytes().zip(fake_hex.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) == 0;
    if name != COOKIE.as_bytes() || !same {
        return Err(Error::Denied("an X11 program showed the wrong cookie".into()));
    }
    let len = |n: usize| if big { (n as u16).to_be_bytes() } else { (n as u16).to_le_bytes() };
    let (rn, rd): (&[u8], &[u8]) = match real {
        Some(r) => (COOKIE.as_bytes(), r),
        None => (&[], &[]),
    };
    let mut out = head.get(..6).unwrap_or_default().to_vec();
    out.extend_from_slice(&len(rn.len()));
    out.extend_from_slice(&len(rd.len()));
    out.extend_from_slice(&[0, 0]);
    for part in [rn, rd] {
        out.extend_from_slice(part);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    out.extend_from_slice(first.get(total..).unwrap_or_default());
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hello(cookie: &[u8; 16]) -> Vec<u8> {
        let mut v = vec![b'l', 0, 11, 0, 0, 0, 18, 0, 16, 0, 0, 0];
        v.extend_from_slice(COOKIE.as_bytes());
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(cookie);
        v
    }
    #[test]
    fn the_made_up_cookie_is_swapped() {
        let fake = "07".repeat(16);
        let h = hello(&[7; 16]);
        assert_eq!(swap_cookie(h.get(..20).unwrap(), &fake, None).unwrap(), None);
        let out = swap_cookie(&h, &fake, Some(&[9; 16])).unwrap().unwrap();
        assert!(out.ends_with(&[9; 16]));
        let none = swap_cookie(&h, &fake, None).unwrap().unwrap();
        assert_eq!(none.len(), 12);
    }
    #[test]
    fn a_wrong_cookie_is_refused() {
        assert!(swap_cookie(&hello(&[8; 16]), &"07".repeat(16), None).is_err());
        assert!(swap_cookie(b"GET / HTTP/1.1", "00", None).is_err());
    }
    /// One `.Xauthority` entry.
    fn entry(family: u16, address: &[u8], number: &str, data: &[u8]) -> Vec<u8> {
        let mut v = family.to_be_bytes().to_vec();
        for part in [address, number.as_bytes(), COOKIE.as_bytes(), data] {
            v.extend(u16::try_from(part.len()).unwrap().to_be_bytes());
            v.extend(part);
        }
        v
    }
    #[test]
    fn the_cookie_is_the_one_for_this_display_and_host() {
        let local = parse(":0").unwrap();
        let far = parse("10.0.0.9:0").unwrap();
        let all = [
            entry(256, b"otherbox", "0", &[1; 16]),
            entry(0, &[10, 0, 0, 8], "0", &[2; 16]),
            entry(256, b"mybox", "1", &[3; 16]),
            entry(256, b"mybox", "0", &[4; 16]),
            entry(0, &[10, 0, 0, 9], "0", &[5; 16]),
        ]
        .concat();
        let pick = |d: &Display| cookie_in(&all, d, Some(b"mybox")).map(|c| c.to_vec());
        assert_eq!(pick(&local), Some(vec![4; 16]));
        assert_eq!(pick(&far), Some(vec![5; 16]));
        assert_eq!(pick(&parse(":7").unwrap()), None);
        // A wild entry fits any host.
        let wild = entry(65535, b"", "7", &[6; 16]);
        assert_eq!(cookie_in(&wild, &parse(":7").unwrap(), None).map(|c| c.to_vec()), Some(vec![6; 16]));
    }
    /// xauth that writes `entry` to the file it is given and ends as told.
    fn fake_xauth(
        entry: Vec<u8>,
        ok: bool,
        said: &'static str,
    ) -> impl FnOnce(Vec<std::ffi::OsString>) -> std::future::Ready<std::io::Result<(bool, String)>> {
        move |args| {
            let words: Vec<_> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
            assert_eq!(&words[..2], ["-q", "-f"]);
            assert_eq!(&words[3..], ["generate", ":0", COOKIE, "untrusted", "timeout", "60"]);
            if !entry.is_empty() {
                std::fs::write(&args[2], &entry).unwrap();
            }
            std::future::ready(Ok((ok, said.to_string())))
        }
    }
    fn local() -> Display {
        Display { host: "127.0.0.1".into(), number: 0, socket: Some("/tmp/.X11-unix/X0".into()) }
    }

    #[tokio::test]
    async fn an_untrusted_cookie_is_the_one_xauth_wrote() {
        let wrote = entry(256, b"mybox", "0", &[9; 16]);
        let got = generate(&local(), fake_xauth(wrote, true, "")).await.unwrap();
        assert_eq!(got.to_vec(), vec![9; 16]);
    }

    #[tokio::test]
    async fn a_cookie_xauth_could_not_make_is_never_made_up() {
        // The X server lacks the SECURITY extension.
        let said = "xauth: (argv):1:  couldn't query Security extension on display \":0\"\n";
        for wrote in [Vec::new(), entry(256, b"mybox", "0", &[9; 16])] {
            let why = generate(&local(), fake_xauth(wrote, false, said)).await.unwrap_err();
            assert!(matches!(&why, NoUntrusted::Failed(t) if t.contains("Security extension")), "{why:?}");
        }
        // It says it went well but wrote nothing.
        let why = generate(&local(), fake_xauth(Vec::new(), true, "")).await.unwrap_err();
        assert!(matches!(why, NoUntrusted::Failed(_)), "{why:?}");
        // It couldn't be started.
        let why =
            generate(&local(), |_| std::future::ready(Err(std::io::Error::other("gone")))).await.unwrap_err();
        assert!(matches!(&why, NoUntrusted::Failed(t) if t.contains("gone")), "{why:?}");
    }

    #[tokio::test]
    async fn the_cookie_s_file_is_gone_even_when_its_folder_can_t_be_removed() {
        let wrote = entry(256, b"mybox", "0", &[9; 16]);
        let (place, held) = (std::sync::Mutex::new(None), std::sync::Mutex::new(None));
        // xauth leaves something in the folder that can't be removed, so the folder can't be either.
        let xauth = |args: Vec<std::ffi::OsString>| {
            let file = std::path::PathBuf::from(&args[2]);
            let stuck = file.with_file_name("0-stuck");
            #[cfg(windows)]
            {
                // Open and shared with no one: Windows removes nothing that is.
                use std::os::windows::fs::OpenOptionsExt;
                let mut how = std::fs::OpenOptions::new();
                how.write(true).create(true).truncate(true).share_mode(0);
                *held.lock().unwrap() = Some(how.open(&stuck).unwrap());
            }
            #[cfg(unix)]
            {
                // A folder that may not be read or changed (the administrator aside) keeps what is in it.
                use std::os::unix::fs::PermissionsExt;
                std::fs::create_dir(&stuck).unwrap();
                std::fs::write(stuck.join("kept"), b"").unwrap();
                std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o000)).unwrap();
                *held.lock().unwrap() = Some(stuck);
            }
            std::fs::write(&file, &wrote).unwrap();
            *place.lock().unwrap() = Some(file);
            std::future::ready(Ok((true, String::new())))
        };
        let got = generate(&local(), xauth).await.unwrap();
        assert_eq!(got.to_vec(), vec![9; 16]);
        let file = place.lock().unwrap().take().unwrap();
        let folder = file.parent().unwrap().to_path_buf();
        let (left, file_left) = (folder.exists(), file.exists());
        // Tidied before anything is said, so a failure leaves nothing behind either.
        let stuck = held.lock().unwrap().take();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(stuck.unwrap(), std::fs::Permissions::from_mode(0o700));
        }
        #[cfg(not(unix))]
        drop(stuck);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(!file_left, "the cookie stayed in its file");
        // The folder itself did stay (unless whoever runs this may remove anything): that is all that may.
        #[cfg(windows)]
        assert!(left);
        let _ = left;
    }

    #[test]
    fn the_cookie_s_folder_is_this_account_s_alone_and_goes_when_dropped() {
        let folder = Private::new().unwrap();
        let at = folder.0.clone();
        assert_eq!(shellglow_osbind::access(&at).unwrap(), shellglow_osbind::Access::Private);
        // What is written into it is no wider than the folder.
        let file = at.join("authority");
        std::fs::write(&file, b"x").unwrap();
        #[cfg(windows)]
        assert_eq!(shellglow_osbind::access(&file).unwrap(), shellglow_osbind::Access::Private);
        drop(folder);
        assert!(!at.exists());
    }

    #[test]
    fn what_xauth_says_is_shown_as_one_plain_line() {
        assert_eq!(last_line("one\n two\u{1b}[31m \n\n"), "two[31m");
        assert_eq!(last_line(&"x".repeat(500)).len(), 200);
    }

    #[test]
    fn display_numbers_past_the_ports_are_refused() {
        assert_eq!(port_of(&parse(":10").unwrap()), Some(6010));
        assert_eq!(port_of(&parse(":65535").unwrap()), None);
    }
    #[test]
    fn displays_are_understood() {
        assert_eq!(parse("host:10.0").unwrap().number, 10);
        assert_eq!(parse(":0").unwrap().host, "127.0.0.1");
        assert!(parse("nothing").is_none());
        let xquartz = "/private/tmp/com.apple.launchd.AbC/org.xquartz:0";
        let d = parse(xquartz).unwrap();
        assert_eq!(d.number, 0);
        if cfg!(unix) {
            assert_eq!((d.host.as_str(), d.socket.as_deref()), ("127.0.0.1", Some(xquartz)));
        }
    }
}
