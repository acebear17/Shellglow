// SPDX-License-Identifier: GPL-3.0-only
//! Files and remote screens of a host, over whatever protocol it uses.

use super::Core;
use crate::fs::FileSystem;
use crate::model::{Host, Protocol};
use crate::secret::Secret;
use crate::session::{Answer, Question};
use crate::transfer::{ftp, local::LocalFs, net as tnet, s3, sftp::Sftp};
use crate::vnc::{VncEvent, VncOptions, VncSession};
use crate::{Error, Result, hosts};
use std::sync::{Arc, OnceLock};

/// The terminal's shell has the same parent as this command, and a terminal for input.
const FOLDER: &str = "for p in $(ps -o pid= --ppid \"$PPID\" 2>/dev/null || pgrep -P \"$PPID\" 2>/dev/null); do case \"$(readlink /proc/$p/fd/0 2>/dev/null)\" in /dev/pts/*) readlink /proc/$p/cwd 2>/dev/null;; esac; done";

/// Marks a remote screen that has offered encryption.
const ENCRYPTED: &str = "vnc_encrypted";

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
    pub async fn session_files(&self, session: &str) -> Result<Arc<dyn FileSystem>> {
        self.allowed(Protocol::Sftp)?;
        let live = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let c = crate::live::lock(&live.ssh).clone();
        let c = c.ok_or_else(|| Error::NotFound("an SSH connection".into()))?;
        let fs = Sftp::open(&c, &live.title()).await?;
        Ok(self.guarded(Arc::new(fs), live.host.as_deref().unwrap_or_default()))
    }
    /// The folder a terminal is in: told by its shell, or read from the server without typing anything.
    pub async fn session_folder(&self, session: &str) -> Option<String> {
        let live = self.session(session)?;
        if let Some(f) = live.folder() {
            return Some(f);
        }
        let c = crate::live::lock(&live.ssh).clone()?;
        let out = c.exec(FOLDER, None, 8192, std::time::Duration::from_secs(5)).await.ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let f = text.lines().next_back()?.trim().to_string();
        f.starts_with('/').then_some(f)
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

    /// Open a remote screen.
    pub async fn open_vnc(&self, host: &str) -> Result<(VncSession, tokio::sync::mpsc::Receiver<VncEvent>)> {
        self.allowed(Protocol::Vnc)?;
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let o = hosts::effective(&h, &self.groups());
        // Like a terminal's connection: not waiting for ever on a silent server, a jump host or a proxy,
        // except while the person is being asked something.
        let reaching = self.reach(&h, &o, o.port.unwrap_or(5900));
        let stream = self.in_time(reaching, "", &h.address, super::CONNECT_TIMEOUT).await?;
        let mut v = VncOptions::new(&h.address);
        v.username.clone_from(&o.username);
        v.password = self.secret_opt(o.password.as_ref()).await?;
        v.view_only = o.read_only.unwrap_or(false);
        v.tls = tnet::Tls::new(None).ok();
        // Once a server has offered encryption, doing without it would mean someone took it away.
        v.require_encryption = h.extra.get(ENCRYPTED).is_some_and(|x| x == "true");
        let required = v.require_encryption;
        let (session, events) = VncSession::connect(Box::new(stream), v).await?;
        if session.is_encrypted()
            && !required
            && let Some(mut kept) = self.store.get::<Host>(host)?
        {
            kept.extra.insert(ENCRYPTED.into(), "true".into());
            self.store.put(&kept)?;
        }
        Ok((session, events))
    }
}
