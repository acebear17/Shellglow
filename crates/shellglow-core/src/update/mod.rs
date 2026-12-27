// SPDX-License-Identifier: GPL-3.0-only
//! New versions of Shellglow, from the project's releases on GitHub (ADR 0019): looking for one, reading what
//! changed, downloading and verifying the file that fits this computer, and starting its installer. Everything
//! happens in the app; no web browser is opened.
//!
//! A file is only kept when its SHA-256 matches the release's `SHA256SUMS` (and GitHub's own digest of it, when
//! GitHub gives one). A build made with the project's release key also requires `SHA256SUMS.sig`, an Ed25519
//! signature of that list by the key, so a release can't be replaced by someone who only reached GitHub.

mod attempts;
mod web;

#[cfg(test)]
mod tests;

pub(crate) use attempts::{Answer, Attempts, helper_of, result_of};
pub use web::{Chunks, Fetched, GitHub, Web};

use crate::tools::{Cancel, hex};
use crate::{Error, Result};
use attempts::errors_of;
use base64::Engine as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The only places a release and its files are fetched from, always over HTTPS.
pub const HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_REDIRECTS: usize = 5;
const MAX_RELEASE: usize = 2 * 1024 * 1024;
const MAX_SUMS: usize = 64 * 1024;
const MAX_SIGNATURE: usize = 1024;
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_NOTES: usize = 400;
const MAX_NOTE: usize = 600;
const SUMS: &str = "SHA256SUMS";
const SIGNATURE: &str = "SHA256SUMS.sig";

/// The public half of the key the project signs its releases with (base64 of 32 bytes), when this build was
/// made with one (`SHELLGLOW_RELEASE_KEY`). Then every update has to carry a valid signature.
pub const RELEASE_KEY: Option<&str> = option_env!("SHELLGLOW_RELEASE_KEY");

/// How this copy of Shellglow was put on the computer, which says which file replaces it and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// The Windows installer, for everyone on the computer (under Program Files). The organisation that put it
    /// there updates it; the built-in updater stays off (ADR 0021 R11).
    Msi,
    /// The Windows installer, for this person only (under `%LOCALAPPDATA%\Programs\Shellglow`).
    MsiUser,
    /// A Debian or Ubuntu package.
    Deb,
    /// A Fedora, RHEL or openSUSE package.
    Rpm,
    /// The Mac app, from its disk image (ADR 0067). The disk image is offered for download, and the person drags
    /// the new app over this one: nothing here replaces it.
    Mac,
    /// A Flatpak bundle (ADR 0017 item 6). The next bundle is offered for download, which the person installs the
    /// way they installed this one: nothing here replaces it.
    Flatpak,
    /// Another way (a package manager Shellglow doesn't drive, or a copy that was built or unpacked by hand):
    /// the person updates it the same way.
    Other,
}

impl Install {
    /// How the running copy was installed.
    #[must_use]
    pub fn here() -> Self {
        let Ok(exe) = std::env::current_exe() else { return Self::Other };
        Self::find(&exe, &|p: &Path| p.exists(), &|name| std::env::var_os(name))
    }

    fn find(
        exe: &Path,
        exists: &dyn Fn(&Path) -> bool,
        var: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    ) -> Self {
        if cfg!(windows) {
            // The installer puts it under Program Files; a copy anywhere else wasn't installed by it. Windows
            // paths ignore case, and the program may have been started through a path written differently.
            let lower = |p: &std::ffi::OsStr| PathBuf::from(p.to_string_lossy().to_lowercase());
            let exe = lower(exe.as_os_str());
            let installed = ["ProgramFiles", "ProgramW6432"]
                .iter()
                .filter_map(|name| var(name))
                .any(|folder| !folder.is_empty() && exe.starts_with(lower(&folder)));
            let mine = var("LOCALAPPDATA").filter(|f| !f.is_empty()).is_some_and(|folder| {
                exe.starts_with(lower(PathBuf::from(folder).join("Programs").join("Shellglow").as_os_str()))
            });
            return if installed {
                Self::Msi
            } else if mine {
                Self::MsiUser
            } else {
                Self::Other
            };
        }
        if cfg!(target_os = "macos") {
            return Self::Mac;
        }
        // Flatpak puts the app's programs under /app, and its own description of the sandbox at the top.
        if exe.starts_with("/app") && exists(Path::new("/.flatpak-info")) {
            return Self::Flatpak;
        }
        if exe != Path::new("/usr/bin/shellglow") {
            return Self::Other;
        }
        if exists(Path::new("/var/lib/dpkg/info/shellglow.list")) {
            Self::Deb
        } else if (exists(Path::new("/usr/bin/dnf")) || exists(Path::new("/usr/bin/zypper")))
            && (exists(Path::new("/var/lib/rpm")) || exists(Path::new("/usr/lib/sysimage/rpm")))
            // An image-based system (Fedora Atomic) installs no package this way.
            && !exists(Path::new("/run/ostree-booted"))
        {
            Self::Rpm
        } else {
            Self::Other
        }
    }

    /// The end of the name of the file that fits this computer, among a release's files.
    fn suffix(self, arch: &str) -> Option<String> {
        match (self, arch) {
            // One installer for both scopes (ADR 0034); `installer` tells it which. The copies named
            // `-<arch>-user.msi` some releases still carry are for 0.3.1, which only knows that name.
            (Self::Msi | Self::MsiUser, "x86_64") => Some("-x64.msi".into()),
            (Self::Msi | Self::MsiUser, "aarch64") => Some("-arm64.msi".into()),
            (Self::Deb, "x86_64") => Some("_amd64.deb".into()),
            (Self::Deb, "aarch64") => Some("_arm64.deb".into()),
            (Self::Rpm, "x86_64" | "aarch64") => Some(format!(".{arch}.rpm")),
            // Apple's names for the two kinds of Mac (packaging/macos/dmg.sh).
            (Self::Mac, "aarch64") => Some("-macos-arm64.dmg".into()),
            (Self::Mac, "x86_64") => Some("-macos-x86_64.dmg".into()),
            (Self::Flatpak, "x86_64" | "aarch64") => Some(format!("-{arch}.flatpak")),
            _ => None,
        }
    }
}

/// A version number: major, minor, patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// Reads `1.2.3` or `v1.2.3`. Test versions (`1.2.3-beta`) and anything else are not versions here.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut parts = text.split('.');
        let mut next = || -> Option<u64> {
            let part = parts.next()?;
            if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        };
        let version = Self(next()?, next()?, next()?);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    url: String,
    /// GitHub's SHA-256 of it, as lowercase hex, when given.
    digest: Option<String>,
}

/// What a line of the release notes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Heading,
    Point,
    Text,
    /// Space between paragraphs.
    Gap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

/// A newer version, ready to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: Version,
    /// Shared, so each look at the offer doesn't copy them.
    pub notes: std::sync::Arc<[Line]>,
    /// The file that replaces this copy; none when the release has nothing for this computer.
    pub file: Option<Asset>,
    sums: Option<Asset>,
    signature: Option<Asset>,
}

impl Offer {
    /// A made-up offer, for pictures of the window: nothing in it can be downloaded.
    #[must_use]
    pub fn example() -> Self {
        let text = "## What's new\n\n- Tabs can be pinned and keep their place.\n- Transfers resume after the connection drops.\n- The AI page lists what each program may do.\n\n## Fixed\n\n- A wrapped line pasted twice is pasted once.";
        Self {
            version: Version(0, 2, 0),
            notes: notes(text).into(),
            file: Some(Asset {
                name: "Shellglow-0.2.0-x64.msi".into(),
                size: 31_457_280,
                url: String::new(),
                digest: None,
            }),
            sums: None,
            signature: None,
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ReleaseFile>,
}

#[derive(Deserialize)]
struct ReleaseFile {
    name: String,
    size: u64,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

/// A downloaded file that checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloaded {
    pub path: PathBuf,
    /// Its SHA-256 (lowercase hex), as the release lists it: checked again just before it is installed.
    pub sha256: String,
}

/// Checks that the file at `path` still has the SHA-256 it was downloaded with. Time passes between the download
/// and the install, so the file is read again right before its installer starts.
pub async fn unchanged(path: &Path, sha256: &str) -> Result<()> {
    if sha256_of(path.to_path_buf()).await? == sha256 {
        return Ok(());
    }
    Err(Error::Denied(format!("{} changed after it was checked, so it isn't installed", path.display())))
}

/// Finds, fetches and checks new versions.
pub struct Updater {
    web: Arc<dyn Web>,
    /// `owner/name` on GitHub.
    repository: String,
    current: Version,
    install: Install,
    arch: String,
    key: Option<[u8; 32]>,
}

impl Updater {
    /// `repository` is the project's address on GitHub (`https://github.com/owner/name`) or `owner/name`.
    pub fn new(web: Arc<dyn Web>, repository: &str, current: &str, install: Install) -> Result<Self> {
        let current =
            Version::parse(current).ok_or_else(|| Error::Invalid(format!("{current} is not a version")))?;
        let repository = repository.trim().trim_end_matches('/').trim_end_matches(".git");
        let repository = repository.strip_prefix("https://github.com/").unwrap_or(repository).to_string();
        let mut parts = repository.split('/');
        let fine = |p: Option<&str>| {
            p.is_some_and(|p| {
                !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            })
        };
        if !(fine(parts.next()) && fine(parts.next()) && parts.next().is_none()) {
            return Err(Error::Invalid(format!("{repository} is not a project on GitHub")));
        }
        // Built without one, the variable may still be there, empty.
        let key = match RELEASE_KEY.filter(|k| !k.trim().is_empty()) {
            Some(text) => Some(release_key(text)?),
            None => None,
        };
        Ok(Self { web, repository, current, install, arch: std::env::consts::ARCH.to_string(), key })
    }

    /// For tests: another computer, another release key.
    #[cfg(test)]
    fn with(mut self, arch: &str, key: Option<[u8; 32]>) -> Self {
        self.arch = arch.to_string();
        self.key = key;
        self
    }

    #[must_use]
    pub fn current(&self) -> Version {
        self.current
    }

    #[must_use]
    pub fn install(&self) -> Install {
        self.install
    }

    /// Whether this build checks releases against the project's key. Without it a file is only known to be the
    /// one GitHub lists, not who made it, so it is offered for download but never installed from here.
    #[must_use]
    pub fn signed(&self) -> bool {
        self.key.is_some()
    }

    /// The newest release, when it is newer than this copy. Test releases and drafts are left out.
    pub async fn check(&self) -> Result<Option<Offer>> {
        let url = format!("https://api.github.com/repos/{}/releases/latest", self.repository);
        let mut got = match self.fetch(&url, "application/vnd.github+json").await {
            Ok(got) => got,
            // No release yet.
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let text = read_all(&mut *got.body, MAX_RELEASE).await?;
        let release: Release = serde_json::from_slice(&text)
            .map_err(|e| Error::Protocol(format!("GitHub's answer can't be read: {e}")))?;
        let Some(version) = Version::parse(&release.tag_name) else { return Ok(None) };
        if release.draft || release.prerelease || version <= self.current {
            return Ok(None);
        }
        let files: Vec<Asset> = release
            .assets
            .into_iter()
            .filter(|a| safe_name(&a.name))
            .map(|a| Asset {
                name: a.name,
                size: a.size,
                url: a.browser_download_url,
                digest: a.digest.and_then(|d| d.strip_prefix("sha256:").map(str::to_ascii_lowercase)),
            })
            .collect();
        let named = |name: &str| files.iter().find(|a| a.name == name).cloned();
        // The file's name carries its version, and the signed list covers the name: an older signed release
        // can't be passed off under a newer number.
        let named_for = version.to_string();
        let file = self.install.suffix(&self.arch).and_then(|end| {
            files
                .iter()
                .find(|a| {
                    a.name.to_ascii_lowercase().ends_with(&end)
                        && a.name.contains(&named_for)
                        && a.size <= MAX_FILE
                })
                .cloned()
        });
        Ok(Some(Offer {
            version,
            notes: notes(release.body.as_deref().unwrap_or_default()).into(),
            file,
            sums: named(SUMS),
            signature: named(SIGNATURE),
        }))
    }

    /// Downloads the offer's file into `folder`, checking it on the way, and gives where it is with the SHA-256
    /// it checked out with. `progress` hears the bytes so far and the whole size. A file that doesn't check out
    /// is removed.
    pub async fn download(
        &self,
        offer: &Offer,
        folder: &Path,
        progress: &(dyn Fn(u64, u64) + Send + Sync),
        cancel: &Cancel,
    ) -> Result<Downloaded> {
        let file = offer.file.as_ref().ok_or_else(|| Error::NotFound("a file for this computer".into()))?;
        let sums = offer.sums.as_ref().ok_or_else(|| Error::Denied(format!("the release has no {SUMS}")))?;
        let list = cancel.guard(self.small(&sums.url, MAX_SUMS)).await??;
        if let Some(key) = &self.key {
            let signature = offer
                .signature
                .as_ref()
                .ok_or_else(|| Error::Denied(format!("the release has no {SIGNATURE}")))?;
            let signature = cancel.guard(self.small(&signature.url, MAX_SIGNATURE)).await??;
            verify(key, &list, &signature)?;
        }
        let want = expected(&list, &file.name)?;
        if file.digest.as_ref().is_some_and(|d| *d != want) {
            return Err(Error::Denied(format!("GitHub's digest of {} isn't the one in {SUMS}", file.name)));
        }
        tokio::fs::create_dir_all(folder).await?;
        let done = folder.join(&file.name);
        // Already here from before, and the same file: nothing to fetch.
        if sha256_of(done.clone()).await.is_ok_and(|have| have == want) {
            progress(file.size, file.size);
            return Ok(Downloaded { path: done, sha256: want });
        }
        let part = folder.join(format!("{}.part", file.name));
        let fetched = cancel.guard(self.fetch_to(file, &part, progress)).await;
        let have = match fetched {
            Ok(Ok(have)) => have,
            Ok(Err(e)) | Err(e) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(e);
            }
        };
        if have != want {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(Error::Denied(format!(
                "{} isn't the file the release lists; it was removed",
                file.name
            )));
        }
        if let Err(e) = tokio::fs::rename(&part, &done).await {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e.into());
        }
        Ok(Downloaded { path: done, sha256: want })
    }

    async fn fetch_to(
        &self,
        file: &Asset,
        part: &Path,
        progress: &(dyn Fn(u64, u64) + Send + Sync),
    ) -> Result<String> {
        let _ = tokio::fs::remove_file(part).await;
        let mut out = tokio::fs::File::from_std(private_file(part)?);
        let mut got = self.fetch(&file.url, "application/octet-stream").await?;
        if got.length.is_some_and(|n| n != file.size) {
            return Err(Error::Protocol(format!("{} isn't the size the release says", file.name)));
        }
        let mut hash = Sha256::new();
        let mut so_far = 0u64;
        progress(0, file.size);
        loop {
            let chunk = got.body.next().await?;
            if chunk.is_empty() {
                break;
            }
            so_far += chunk.len() as u64;
            if so_far > file.size {
                return Err(Error::Protocol(format!("{} is larger than the release says", file.name)));
            }
            hash.update(&chunk);
            tokio::io::AsyncWriteExt::write_all(&mut out, &chunk).await?;
            progress(so_far, file.size);
        }
        if so_far != file.size {
            return Err(Error::Protocol(format!("{} ended early", file.name)));
        }
        out.sync_all().await?;
        Ok(hex(&hash.finalize()))
    }

    async fn small(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        let mut got = self.fetch(url, "application/octet-stream").await?;
        read_all(&mut *got.body, limit).await
    }

    /// Gets `url`, following GitHub's redirects to where its files are kept, never anywhere else.
    async fn fetch(&self, url: &str, accept: &str) -> Result<Fetched> {
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            let (host, target) = place(&url)?;
            let got = self.web.get(&host, &target, accept).await?;
            match got.status {
                200 => return Ok(got),
                301 | 302 | 303 | 307 | 308 => {
                    let to =
                        got.location.ok_or_else(|| Error::Protocol("a redirect without a place".into()))?;
                    url = if to.starts_with('/') && !to.starts_with("//") {
                        format!("https://{host}{to}")
                    } else {
                        to
                    };
                }
                404 => return Err(Error::NotFound(url)),
                status => return Err(Error::Protocol(format!("GitHub answered {status}"))),
            }
        }
        Err(Error::Protocol("too many redirects".into()))
    }
}

/// The host and the path of an address Shellglow may fetch updates from.
fn place(url: &str) -> Result<(String, String)> {
    let refused = || Error::Denied(format!("{url} is not a place updates come from"));
    let rest = url.strip_prefix("https://").ok_or_else(refused)?;
    let (host, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, "/"),
    };
    let host = host.to_ascii_lowercase();
    if !HOSTS.contains(&host.as_str()) || path.contains(['\r', '\n', ' ', '#']) {
        return Err(refused());
    }
    Ok((host, path.to_string()))
}

async fn read_all(body: &mut dyn Chunks, limit: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let more = body.next().await?;
        if more.is_empty() {
            return Ok(out);
        }
        if out.len() + more.len() > limit {
            return Err(Error::Protocol("the answer is too large".into()));
        }
        out.extend_from_slice(&more);
    }
}

/// A plain file name: letters, digits and `._+~-`, not hidden, not too long.
fn safe_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && !name.starts_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+~-".contains(&b))
}

/// The SHA-256 `SHA256SUMS` gives for `name` (lines of `<hex>  <name>`, or `<hex> *<name>`).
fn expected(list: &[u8], name: &str) -> Result<String> {
    let text = String::from_utf8_lossy(list);
    let text = text.trim_start_matches('\u{feff}');
    text.lines()
        .filter_map(|line| {
            let (hash, file) = line.trim().split_once(char::is_whitespace)?;
            let file = file.trim_start().trim_start_matches('*');
            (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| hash.to_ascii_lowercase())
        })
        .next()
        .ok_or_else(|| Error::Denied(format!("{SUMS} doesn't list {name}")))
}

fn release_key(text: &str) -> Result<[u8; 32]> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|_| Error::Invalid("the release key isn't base64".into()))?;
    <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| Error::Invalid("the release key isn't 32 bytes".into()))
}

/// Checks the Ed25519 signature (base64 of 64 bytes) of `list` by `key`.
fn verify(key: &[u8; 32], list: &[u8], signature: &[u8]) -> Result<()> {
    let refused = || Error::Denied(format!("{SUMS} isn't signed by the project's release key"));
    let text = std::str::from_utf8(signature).map_err(|_| refused())?;
    let signature = base64::engine::general_purpose::STANDARD.decode(text.trim()).map_err(|_| refused())?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(list, &signature)
        .map_err(|_| refused())
}

/// The SHA-256 of a file, read away from the threads that serve the network.
async fn sha256_of(path: PathBuf) -> std::io::Result<String> {
    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(path)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        Ok(hex(&hash.finalize()))
    })
    .await
    .map_err(std::io::Error::other)?
}

/// A new file only this account can read, so nobody else can change it between the check and the install.
fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// The release notes (Markdown) as plain lines: headings, points and text, with links and marks left out.
#[must_use]
pub fn notes(markdown: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut fenced = false;
    for raw in markdown.lines() {
        if out.len() >= MAX_NOTES {
            break;
        }
        let line = raw.trim();
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        let (kind, text) = if fenced {
            (LineKind::Text, raw.trim_end())
        } else if line.is_empty() {
            (LineKind::Gap, "")
        } else if let Some(heading) = line.strip_prefix('#') {
            (LineKind::Heading, heading.trim_start_matches('#').trim())
        } else if let Some(point) = ["- ", "* ", "+ "].iter().find_map(|p| line.strip_prefix(p)) {
            (LineKind::Point, point.trim())
        } else {
            (LineKind::Text, line)
        };
        // Runs of empty lines become one gap, and none comes first.
        if kind == LineKind::Gap && out.last().is_none_or(|l| l.kind == LineKind::Gap) {
            continue;
        }
        // Cut before the marks are read, so one very long line costs no more than a short one.
        let text =
            text.char_indices().nth(MAX_NOTE * 2).map_or(text, |(at, _)| text.get(..at).unwrap_or(text));
        let text = if fenced { text.to_string() } else { plain(text) };
        let text: String = text.chars().filter(|c| !c.is_control()).take(MAX_NOTE).collect();
        out.push(Line { kind, text });
    }
    while out.last().is_some_and(|l| l.kind == LineKind::Gap) {
        out.pop();
    }
    out
}

/// Markdown marks left out: `[words](link)` keeps its words, `**`, `__` and `` ` `` go, images and HTML tags go.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '!' && rest.get(1..).is_some_and(|r| r.starts_with('[')) {
            // An image: nothing to read.
            if let Some(end) = link_end(rest.get(1..).unwrap_or_default()) {
                rest = rest.get(1 + end..).unwrap_or_default();
                continue;
            }
        }
        if c == '['
            && let Some(end) = link_end(rest)
        {
            let words = rest.get(1..).and_then(|r| r.split_once(']')).map(|(w, _)| w).unwrap_or_default();
            out.push_str(&plain(words));
            rest = rest.get(end..).unwrap_or_default();
            continue;
        }
        if c == '<'
            && let Some(end) = rest.find('>').filter(|e| *e > 1 && *e < 200)
        {
            let inside = rest.get(1..end).unwrap_or_default();
            // A web address in brackets stays; a tag goes.
            if inside.starts_with("http") {
                out.push_str(inside);
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            continue;
        }
        if rest.starts_with("**") || rest.starts_with("__") {
            rest = rest.get(2..).unwrap_or_default();
            continue;
        }
        if c == '`' {
            rest = rest.get(1..).unwrap_or_default();
            continue;
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    out
}

/// Where `[words](link)` at the start of `text` ends, when it is one.
fn link_end(text: &str) -> Option<usize> {
    let close = text.find("](")?;
    if text.get(1..close)?.contains('[') {
        return None;
    }
    let after = close + 2;
    let end = text.get(after..)?.find(')')?;
    Some(after + end + 1)
}

/// What a copy of Shellglow kept outside its install folder is asked to do, on its command line.
#[derive(Debug, PartialEq, Eq)]
pub struct Finish {
    /// The attempt this is, as the profile knows it (`attempts`).
    pub(crate) attempt: String,
    /// The Windows installer to run.
    pub(crate) file: PathBuf,
    /// The Shellglow to open after it.
    pub(crate) then: PathBuf,
    /// What the closed copy was started with; the one opened after it gets the same.
    pub(crate) started_with: Vec<std::ffi::OsString>,
}

impl Finish {
    /// The option that asks for it. It comes first.
    pub const OPTION: &str = "--finish-update";

    pub(crate) fn into_args(self) -> Vec<std::ffi::OsString> {
        let mut all = vec![Self::OPTION.into(), self.attempt.into(), self.file.into(), self.then.into()];
        all.extend(self.started_with);
        all
    }

    /// Reads what comes after the option. A window of a version up to 0.3.1, whose program was replaced while it was
    /// open, gives no name: the attempt then has one nobody asks for, and nothing is told about it.
    #[must_use]
    pub fn from_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<Self> {
        let first = args.next()?;
        let named = first.to_str().filter(|a| is_attempt(a)).map(String::from);
        let (attempt, file) = match named {
            Some(attempt) => (attempt, args.next()?),
            None => (crate::model::new_id(), first),
        };
        Some(Self { attempt, file: file.into(), then: args.next()?.into(), started_with: args.collect() })
    }
}

/// Run by a copy of Shellglow kept outside its install folder: waits for the window that started it to end
/// (its input closes when that process is gone), runs the Windows installer, waits for it, then opens
/// Shellglow again: the new version, or the one that was there when the install didn't happen (the person said
/// no, or it failed). So nobody is left without it.
pub fn finish_update(update: &Finish) -> Result<()> {
    let Finish { attempt, file, then, started_with } = update;
    if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("msi")) {
        return Err(Error::Denied("only a Windows installer is run here".into()));
    }
    // The scope of the copy being replaced, from where it is: the installer keeps it.
    let install = Install::find(then, &|p: &Path| p.exists(), &|name| std::env::var_os(name));
    if !matches!(install, Install::Msi | Install::MsiUser) {
        return Err(Error::Denied("only a copy the Windows installer put in place is updated here".into()));
    }
    let (program, args) = installer(install, file, &|p: &Path| p.exists())
        .ok_or_else(|| Error::Unsupported("the installer".into()))?;
    // The window that started this holds the other end of our input until it has ended, so its files can be
    // replaced; a minute at most, in case something keeps it open.
    let (ended, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut Vec::new());
        let _ = ended.send(());
    });
    let _ = wait.recv_timeout(std::time::Duration::from_secs(60));
    // Windows lets go of a program's files a moment after it ends.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let folder = file.parent().unwrap_or(Path::new("."));
    let mut installer = std::process::Command::new(program);
    installer.args(args);
    let told = run_installer(installer, folder, attempt);
    std::process::Command::new(then)
        .args(started_with)
        .current_dir(then.parent().unwrap_or(folder))
        .spawn()?;
    // Only now: Shellglow opens again whether or not it can say how the update went.
    told?;
    Ok(())
}

/// Runs the Windows installer and leaves what it answered in `folder`, for a window of the profile that has the attempt
/// on record (`attempts`). The files carry the attempt's name, so nothing an earlier one left, or another one writes at
/// the same time, is ever taken for this one's. When the answer can't be left there, nothing is told.
fn run_installer(mut installer: std::process::Command, folder: &Path, attempt: &str) -> std::io::Result<()> {
    let errors = folder.join(errors_of(attempt));
    // Run from the download's folder, not the install folder, which the installer may need to remove.
    let code = installer
        // Its errors only: they name what was missing.
        .arg("/le")
        .arg(&errors)
        .current_dir(folder)
        .status()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(-1);
    let wanted = if code == REFUSED {
        read_start(&errors, LONGEST_ERRORS).ok().and_then(|log| runtime_wanted(&log))
    } else {
        None
    };
    let text = match wanted {
        Some((minor, runtime)) => format!("{code} {RUNTIME_MAJOR}.{minor} {}\n", runtime.name()),
        None => code.to_string(),
    };
    // Whole or not at all: under another name first.
    let part = folder.join(format!("{}.part", result_of(attempt)));
    let written =
        std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, folder.join(result_of(attempt))));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// The start of a file, at most `limit` bytes of it.
fn read_start(file: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut start = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(file)?, limit), &mut start)?;
    Ok(start)
}

/// Where the copy that ran the Windows installer leaves its exit code, beside the downloaded file: this name and the
/// attempt's (`result_of`). When the installer stopped for want of Microsoft's C++ runtime, the version it needs and
/// the processor it is for come after it and end the line: "1603 14.52 ARM64\n". Copies up to 0.3.1 leave the exit
/// code alone, under this name alone.
pub(crate) const INSTALLER_RESULT: &str = "installer-result";

/// Only a name `model::new_id` makes: it becomes part of a file's name.
fn is_attempt(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The Windows installer's exit code when it refuses or fails.
const REFUSED: i32 = 1603;

/// The version of Microsoft's C++ runtime that its packages (`Runtime`) offer and the installer asks for: 14 and a
/// number.
const RUNTIME_MAJOR: u16 = 14;

/// Its result is a few characters, and its errors a few lines. No more is read, whatever is there.
const LONGEST_RESULT: u64 = 64;
const LONGEST_ERRORS: u64 = 256 * 1024;

/// Microsoft's C++ runtime for one kind of processor. Which one is needed depends on the installer that was refused,
/// not on the copy of Shellglow that says so: on an ARM64 computer, copies for either processor can share a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    X64,
    Arm64,
}

impl Runtime {
    pub const ALL: [Self; 2] = [Self::X64, Self::Arm64];

    /// The processor, as the installer's words name it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "ARM64",
        }
    }

    /// Only by exactly that name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|runtime| runtime.name() == name)
    }

    /// Where Microsoft offers it, as the installer's page says it (`packaging/windows/runtime.wxs`).
    #[must_use]
    pub const fn address(self) -> &'static str {
        match self {
            Self::X64 => "https://aka.ms/vc14/vc_redist.x64.exe",
            Self::Arm64 => "https://aka.ms/vc14/vc_redist.arm64.exe",
        }
    }
}

/// What the Windows installer answered, when the person should hear about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallerSaid {
    /// Installed; Windows finishes replacing files in use at the next restart.
    Restart,
    /// Another installation was running, so nothing was installed.
    Busy,
    /// It needs this version of Microsoft's C++ runtime or a later one, for this processor, so nothing was changed.
    Runtime { major: u16, minor: u16, runtime: Runtime },
    /// It stopped with this code; the version that was there stays.
    Failed(i32),
}

/// What the text in an attempt's result means for the person. The runtime only when the text is exactly what
/// `run_installer` writes for it; with anything else after the exit code, the exit code alone.
fn installer_told(result: &str) -> Option<InstallerSaid> {
    let code = result.split_whitespace().next()?.parse().ok()?;
    let wanted = result
        .strip_prefix("1603 14.")
        .and_then(|r| r.strip_suffix('\n'))
        .and_then(|r| r.split_once(' '))
        .and_then(|(minor, name)| Some((runtime_minor(minor)?, Runtime::named(name)?)));
    match wanted {
        Some((minor, runtime)) => Some(InstallerSaid::Runtime { major: RUNTIME_MAJOR, minor, runtime }),
        None => installer_said(code),
    }
}

/// Microsoft's C++ runtime the installer asks for, with the second number of its version, when that is the error in its
/// log. The line has to be whole, and be that of `RefuseRuntime` in `packaging/windows/runtime.wxl`: copies that are out
/// there read what later installers write, so other words there leave them with the exit code.
fn runtime_wanted(log: &[u8]) -> Option<(u16, Runtime)> {
    // UTF-16, as Windows Installer writes it. With anything damaged in it, none of it counts.
    let (pairs, []) = log.as_chunks::<2>() else { return None };
    let units: Vec<u16> = pairs.iter().copied().map(u16::from_le_bytes).collect();
    let text = String::from_utf16(&units).ok()?;
    let mut wanted = text.lines().filter_map(refused_for);
    let first = wanted.next()?;
    wanted.all(|other| other == first).then_some(first)
}

/// What a line of the installer's errors asks for, when it is the refusal for want of the runtime. The processor it
/// names and the address have to belong together.
fn refused_for(line: &str) -> Option<(u16, Runtime)> {
    let after = line
        .trim_start_matches('\u{feff}')
        .strip_prefix("Shellglow needs the Microsoft Visual C++ v14 Redistributable (")?;
    let (name, after) = after.split_once(") 14.")?;
    let runtime = Runtime::named(name)?;
    let (minor, after) = after.split_once(" or later. Found: ")?;
    let (_found, after) = after.split_once(". Nothing was changed. Install it as an administrator from ")?;
    if after.strip_prefix(runtime.address())? != ", then try again." {
        return None;
    }
    Some((runtime_minor(minor)?, runtime))
}

/// The second number of the runtime's version, as the installer can ask for it: the compiler leaves it in one byte of a
/// program's header, and 0 is refused when the installer is built. No sign, no zero in front.
fn runtime_minor(text: &str) -> Option<u16> {
    text.parse().ok().filter(|n: &u16| (1..=255).contains(n) && n.to_string() == text)
}

/// What the Windows installer's exit code means for the person, when it isn't plain success.
#[must_use]
pub fn installer_said(code: i32) -> Option<InstallerSaid> {
    match code {
        // Done; or the person said no to the administrator prompt.
        0 | 1602 => None,
        1641 | 3010 => Some(InstallerSaid::Restart),
        1618 => Some(InstallerSaid::Busy),
        code => Some(InstallerSaid::Failed(code)),
    }
}

/// The program and arguments that put a downloaded file in place.
#[must_use]
pub fn installer(
    install: Install,
    file: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<(PathBuf, Vec<std::ffi::OsString>)> {
    let file = file.as_os_str().to_os_string();
    let args = |words: &[&str]| -> Vec<std::ffi::OsString> {
        let mut all: Vec<std::ffi::OsString> = words.iter().map(Into::into).collect();
        all.push(file.clone());
        all
    };
    match install {
        Install::Msi | Install::MsiUser => {
            // The full path, so no other program of that name is started in its place.
            let windows =
                std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
            let mut all = args(&["/i"]);
            // The scope it is in now (ADR 0034): the installer alone would install for one person.
            let scope: &[&str] = if install == Install::Msi {
                &["ALLUSERS=1"]
            } else {
                &["ALLUSERS=2", "MSIINSTALLPERUSER=1"]
            };
            all.extend(scope.iter().map(Into::into));
            all.extend(["/passive", "/norestart"].map(Into::into));
            Some((windows.join("System32").join("msiexec.exe"), all))
        }
        Install::Deb if exists(Path::new("/usr/bin/pkexec")) => Some((
            "/usr/bin/pkexec".into(),
            args(&["/usr/bin/apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=120"]),
        )),
        Install::Rpm if exists(Path::new("/usr/bin/pkexec")) && exists(Path::new("/usr/bin/dnf")) => {
            Some(("/usr/bin/pkexec".into(), args(&["/usr/bin/dnf", "install", "-y", "--nogpgcheck"])))
        }
        Install::Rpm if exists(Path::new("/usr/bin/pkexec")) && exists(Path::new("/usr/bin/zypper")) => {
            Some((
                "/usr/bin/pkexec".into(),
                args(&["/usr/bin/zypper", "--non-interactive", "install", "--allow-unsigned-rpm"]),
            ))
        }
        _ => None,
    }
}
