// SPDX-License-Identifier: GPL-3.0-only
//! Files and remote screens of a host, over whatever protocol it uses.

use super::Core;
use crate::fs::{EntryKind, FileSystem};
use crate::live::{Live, State, lock};
use crate::model::{Host, Protocol};
use crate::secret::Secret;
use crate::session::{Answer, Question, cd};
use crate::terminal::input::{Key, Mods};
use crate::transfer::{azure, ftp, gcs, local::LocalFs, net as tnet, s3, sftp::Sftp, webdav};
use crate::{Error, Result, hosts};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// The terminal's shell has the same parent as this command, and a terminal for input.
const FOLDER: &str = "for p in $(ps -o pid= --ppid \"$PPID\" 2>/dev/null || pgrep -P \"$PPID\" 2>/dev/null); do case \"$(readlink /proc/$p/fd/0 2>/dev/null)\" in /dev/pts/*) readlink /proc/$p/cwd 2>/dev/null;; esac; done";

/// What the system says of a terminal's shell, nothing being typed to find out: this one of a shell of this computer,
/// its server over SSH.
async fn probe(live: &Live) -> cd::Probe {
    let place = lock(&live.place).clone();
    if let Some(place) = place {
        return tokio::task::spawn_blocking(move || place.probe()).await.unwrap_or_default();
    }
    let server = lock(&live.ssh).clone();
    let Some(server) = server else { return cd::Probe::default() };
    let said = server.exec(cd::ASK_SERVER, None, 8192, Duration::from_secs(5)).await;
    said.map(|said| cd::Probe::of_server(&said)).unwrap_or_default()
}

impl Core {
    /// This computer's files. Always the same one, so a transfer can tell when both ends are here.
    pub fn local_files(&self) -> Arc<dyn FileSystem> {
        static HERE: OnceLock<Arc<LocalFs>> = OnceLock::new();
        HERE.get_or_init(|| Arc::new(LocalFs::new())).clone()
    }
    /// Run a tool by name, as far as policy allows it.
    pub async fn run_tool(
        &self,
        tool: &str,
        a: &str,
        b: &str,
        cancel: &crate::tools::Cancel,
    ) -> Result<String> {
        crate::tools::run::run_allowed(tool, a, b, &self.settings, cancel).await
    }
    /// [`Core::run_tool`], telling `progress` how far a long tool (the network scan) has got.
    pub async fn run_tool_with(
        &self,
        tool: &str,
        a: &str,
        b: &str,
        cancel: &crate::tools::Cancel,
        progress: crate::tools::run::Progress,
    ) -> Result<String> {
        crate::tools::run::run_allowed_with(tool, a, b, &self.settings, cancel, Some(progress)).await
    }
    /// Reaches a host's server the way the host says: through its proxy or other hosts.
    fn dial_for(&self, h: &Host) -> Result<tnet::Dial> {
        let core = self.arc()?;
        let h = h.clone();
        Ok(Arc::new(move |host, port| {
            let (core, mut h) = (core.clone(), h.clone());
            Box::pin(async move {
                let o = hosts::effective(&h, &core.groups());
                h.address = host;
                Ok(Box::new(core.reach(&h, &o, port).await?) as tnet::BoxStream)
            })
        }))
    }
    /// A host's files.
    pub async fn files(&self, host: &str) -> Result<Arc<dyn FileSystem>> {
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let o = hosts::effective(&h, &self.groups());
        let extra = |k: &str| h.extra.get(k).cloned().unwrap_or_default();
        let user = o.username.clone().unwrap_or_default();
        match h.protocol {
            Protocol::Ftp => {
                self.allowed(Protocol::Ftp)?;
                let security = match extra("security").as_str() {
                    "implicit" => ftp::FtpSecurity::ImplicitTls,
                    "plain" => ftp::FtpSecurity::Plain,
                    _ => ftp::FtpSecurity::ExplicitTls,
                };
                let usual = if security == ftp::FtpSecurity::ImplicitTls { 990 } else { 21 };
                let user = if user.is_empty() { "anonymous".to_string() } else { user };
                let have = self.secret_opt(o.password.as_ref()).await?;
                let pass = self.need_password(have, &user, &h.address).await?;
                let cfg = ftp::FtpConfig::new(&h.address, o.port.unwrap_or(usual), &user, pass, security);
                let fs =
                    ftp::FtpFs::connect(cfg, self.dial_for(&h)?, tnet::Tls::new(None)?, tnet::system_clock());
                Ok(self.guarded(Arc::new(fs.await?), host))
            }
            Protocol::S3 => {
                self.allowed(Protocol::S3)?;
                let have = self.secret_opt(o.password.as_ref()).await?;
                let key = self.need_password(have, &user, &h.label).await?;
                let region =
                    Some(extra("region")).filter(|r| !r.is_empty()).unwrap_or_else(|| "us-east-1".into());
                let mut cfg = if h.address.is_empty() {
                    s3::S3Config::new(&region, &user, key)
                } else {
                    s3::S3Config::custom(&h.address, &region, &user, key)
                };
                cfg.bucket = Some(extra("bucket")).filter(|b| !b.is_empty());
                let fs = s3::S3Fs::new(cfg, self.dial_for(&h)?, tnet::Tls::new(None)?, tnet::system_clock())?;
                Ok(self.guarded(Arc::new(fs), host))
            }
            Protocol::WebDav => {
                self.allowed(Protocol::WebDav)?;
                // Without a user name the server is tried as one that asks nobody to sign in.
                let pass = if user.is_empty() {
                    None
                } else {
                    let have = self.secret_opt(o.password.as_ref()).await?;
                    Some(self.need_password(have, &user, &h.label).await?)
                };
                let cfg = webdav::WebDavConfig::new(&h.address, &user, pass);
                let fs = webdav::WebDavFs::new(cfg, self.dial_for(&h)?, tnet::Tls::new(None)?)?;
                Ok(self.guarded(Arc::new(fs), host))
            }
            Protocol::AzureBlob => {
                self.allowed(Protocol::AzureBlob)?;
                // The account key or the SAS token, as the host says which.
                let have = self.secret_opt(o.password.as_ref()).await?;
                let secret = self.need_password(have, &user, &h.label).await?;
                let sign_in = azure::AzureSignIn::chosen(&extra("signin"), secret)?;
                let address = Some(h.address.as_str()).filter(|a| !a.trim().is_empty());
                let mut cfg = azure::AzureConfig::new(&user, address, sign_in);
                cfg.container = Some(extra("container")).filter(|c| !c.is_empty());
                let fs = azure::AzureFs::new(
                    cfg,
                    self.dial_for(&h)?,
                    tnet::Tls::new(None)?,
                    tnet::system_clock(),
                )?;
                Ok(self.guarded(Arc::new(fs), host))
            }
            Protocol::Gcs => {
                self.allowed(Protocol::Gcs)?;
                // The HMAC secret, or the whole service account key, as the host says which.
                let have = self.secret_opt(o.password.as_ref()).await?;
                let secret = self.need_password(have, &user, &h.label).await?;
                let sign_in = gcs::GcsSignIn::chosen(&extra("signin"), &user, secret)?;
                let address = Some(h.address.as_str()).filter(|a| !a.trim().is_empty());
                let mut cfg = gcs::GcsConfig::new(sign_in, address);
                cfg.bucket = Some(extra("bucket")).filter(|b| !b.is_empty());
                let fs = gcs::open(cfg, self.dial_for(&h)?, tnet::Tls::new(None)?, tnet::system_clock())?;
                Ok(self.guarded(Arc::new(fs), host))
            }
            _ => Ok(self.guarded(self.sftp(host).await?, host)),
        }
    }
    /// A saved host's files over SSH, without policy before its changes: only for [`Core::guarded`].
    pub(super) async fn sftp(&self, host: &str) -> Result<Arc<dyn FileSystem>> {
        self.allowed(Protocol::Sftp)?;
        let label = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?.label;
        Ok(Arc::new(Sftp::open(&self.ssh(host).await?, &label).await?))
    }
    /// The files of the server a terminal is on, over that terminal's own connection: nothing is asked again.
    /// For a shell of this computer, this computer's files.
    pub async fn session_files(&self, session: &str) -> Result<Arc<dyn FileSystem>> {
        let live = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        if live.is_here() {
            return Ok(self.local_files());
        }
        self.allowed(Protocol::Sftp)?;
        let c = crate::live::lock(&live.ssh).clone();
        let c = c.ok_or_else(|| Error::NotFound("an SSH connection".into()))?;
        let fs = Sftp::open(&c, &live.title()).await?;
        Ok(self.guarded(Arc::new(fs), live.host.as_deref().unwrap_or_default()))
    }
    /// The folder a terminal is in: told by its shell, or read from the server without typing anything.
    pub async fn session_folder(&self, session: &str) -> Option<String> {
        let live = self.session(session)?;
        let place = crate::live::lock(&live.place).clone();
        if let Some(place) = place {
            let told = live.folder();
            let found = tokio::task::spawn_blocking(move || place.find(told)).await.ok()??;
            // Once the shell has ended, this is what is still known.
            if let Some(place) = crate::live::lock(&live.place).as_mut() {
                place.last.clone_from(&found);
            }
            return Some(found);
        }
        if let Some(f) = live.folder() {
            return Some(f);
        }
        let c = crate::live::lock(&live.ssh).clone()?;
        let out = c.exec(FOLDER, None, 8192, std::time::Duration::from_secs(5)).await.ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let f = text.lines().next_back()?.trim().to_string();
        f.starts_with('/').then_some(f)
    }
    /// Change Directory Here: takes the shell of a terminal to a folder of the files shown beside it, by typing `cd`
    /// into that terminal alone, as the person would. `Run` sends it with Enter, only where the system and the screen
    /// both show that the shell waits at an empty prompt; `Type` leaves it on the line for the person to look at and
    /// send. Otherwise nothing is typed, and the outcome says why, with the line for the person to use themselves.
    pub async fn change_folder(
        &self,
        session: &str,
        files: Arc<dyn FileSystem>,
        folder: &str,
        how: cd::How,
    ) -> Result<cd::Outcome> {
        use cd::{Outcome, Refused};
        // What the terminal shows from now on is newer than all that is asked here.
        let asked = Instant::now();
        let Some(live) = self.session(session) else { return Ok(Outcome::Refused(Refused::NotConnected)) };
        let here = live.is_here();
        // Only a terminal whose own files these are: its server's over SSH, or this computer's beside its shell.
        if (!here && live.protocol != Protocol::Ssh) || files.is_this_computer() != here {
            return Ok(Outcome::Refused(Refused::Elsewhere));
        }
        if live.state() != State::Ready {
            return Ok(Outcome::Refused(Refused::NotConnected));
        }
        // The person can write a path that goes up (`..`), which this computer's files don't take, or starts in their
        // home folder. Only the server knows where that leads: a shell takes a `..` back from the text alone, also
        // after a link to somewhere else.
        let real;
        let folder = if here || folder.starts_with('/') && !folder.split('/').any(|part| part == "..") {
            folder
        } else {
            real = files.real_path(folder).await?;
            &real
        };
        let to = match cd::Destination::new(folder, here) {
            Ok(to) => to,
            Err(why) => return Ok(Outcome::Refused(why)),
        };
        // Looked at only now that it is known to be on this computer or the server: a look at a network path would
        // sign in to another.
        if files.stat(folder).await?.kind != EntryKind::Folder {
            return Ok(Outcome::Refused(Refused::NotFolder));
        }
        // Last, so that what the system says still holds when the line is typed.
        let probe = probe(&live).await;
        let outcome = live.change_folder(&to, how, probe, asked);
        if outcome == Outcome::Done && how == cd::How::Run {
            // As after the person's own Enter, Assist learns the prompt anew: it may show the folder.
            self.assist_typed(session, &Key::Enter, Mods::default());
        }
        Ok(outcome)
    }
    async fn need_password(&self, have: Option<Secret>, user: &str, host: &str) -> Result<Secret> {
        if let Some(p) = have {
            return Ok(p);
        }
        let q = Question::Password { user: user.into(), host: host.into(), retry: false };
        match self.prompter("").ask(q).await {
            Answer::Text(v) => v.into_iter().next().ok_or(Error::Cancelled),
            _ => Err(Error::Cancelled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assist::screen::QUIET;
    use crate::engine::Parts;
    use crate::secrets::{MemoryKeychain, VaultPlace};
    use crate::transfer::testing::MemFs;
    use cd::{How, Outcome, Wait};

    /// It can be a program's, which has ended by the time the system is asked.
    #[tokio::test]
    async fn what_a_terminal_shows_while_its_folder_is_changed_is_newer_than_what_the_system_says() {
        let dir = std::env::temp_dir().join(format!("sy-files-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut parts = Parts::system(&dir, Arc::new(|_| {}), tokio::runtime::Handle::current()).unwrap();
        parts.keychain = Arc::new(MemoryKeychain::new());
        parts.vault = VaultPlace::pretend(dir.join("vault"));
        (parts.web, parts.passbolt, parts.keepassxc, parts.knock) = (None, None, None, None);
        let core = Core::new(parts).unwrap();
        let (link, _end) = crate::session::link();
        let live = core.open_link_as("web", link, (80, 24), Protocol::Ssh);
        let files = Arc::new(MemFs::new("web"));
        files.put("/srv/a", b"", 0);
        let until = async |so: &dyn Fn() -> bool| {
            let soon = async {
                while !so() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(60), soon).await.expect("it never happened");
        };
        until(&|| live.state() == State::Ready).await;
        live.feed(b"$ ");
        // This server says nothing of its terminals: without anything new, the line could be the shell's prompt.
        for (shown, why) in [("", Wait::Unsure { looks: true }), ("\r\n$ ", Wait::Busy)] {
            until(&|| live.quiet_for() > QUIET).await;
            let (looks, go_on) = files.hold_look_once_finished();
            files.finish("/srv/a").await.unwrap();
            let meanwhile = async {
                looks.notified().await;
                if !shown.is_empty() {
                    live.feed(shown.as_bytes());
                }
                until(&|| live.quiet_for() > QUIET).await;
                go_on.notify_one();
            };
            let change = core.change_folder(&live.id, files.clone(), "/srv", How::Run);
            let both = async { tokio::join!(change, meanwhile) };
            let both = tokio::time::timeout(Duration::from_secs(60), both).await;
            let (came, ()) = both.expect("the folder is looked at");
            assert_eq!(came.unwrap(), Outcome::Waits { why, line: Some("cd '/srv'".into()) }, "{shown:?}");
        }
        live.close();
        // Until then its database is open, and Windows deletes no open file.
        drop(core);
        let _ = std::fs::remove_dir_all(dir);
    }
}
