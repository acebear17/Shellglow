// SPDX-License-Identifier: GPL-3.0-only
//! New versions, for the window: looked for in the background once a day (never at start-up), shown when the
//! person wants them, downloaded and checked in the app, and installed by the system's own installer (ADR 0019).

use super::{Core, Event};
use crate::live::lock;
use crate::tools::Cancel;
use crate::update::{
    Answer, Attempts, Finish, Install, InstallerSaid, Line, Offer, Updater, helper_of, installer,
};
use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often the background looks for a new version.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How soon it looks again when looking failed (no network at start-up, say).
const RETRY: Duration = Duration::from_secs(60 * 60);
/// How long "Remind me later" keeps it quiet.
const LATER: u64 = 24 * 60 * 60;
/// How often progress is told to the window.
const PROGRESS_EVERY: Duration = Duration::from_millis(150);
const SKIPPED: &str = "updates.skipped";
const QUIET_UNTIL: &str = "updates.later";
pub(super) const CHECK: &str = "updates.check";

/// Where an update is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStep {
    #[default]
    Idle,
    /// Looking, because the person asked.
    Checking,
    /// The person asked and this is the newest.
    Newest,
    Downloading {
        done: u64,
        total: u64,
    },
    /// Downloaded and checked, kept where the person can find it.
    Saved(PathBuf),
    /// Downloaded and checked for installing: waits for the person to let Shellglow close.
    Ready(PathBuf),
    /// The system's installer was asked and is working.
    Installing,
    /// The installer is replacing Shellglow: the window should close now.
    Close,
    /// Installed (Linux) while the person kept working: the next start is the new version.
    Installed,
    Failed(String),
}

/// What the window shows about updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateView {
    /// Whether looking for updates is allowed (the `updates.check` setting).
    pub allowed: bool,
    /// The organisation updates this copy: policy is present, or it was installed for everyone on the computer
    /// (ADR 0021 R11). Then the built-in updater is off.
    pub managed: bool,
    pub current: String,
    /// The newer version, empty when there is none.
    pub version: String,
    pub notes: Arc<[Line]>,
    /// The file that would be downloaded, empty when the release has nothing for this computer.
    pub file: String,
    pub size: u64,
    /// The file can be installed from here; otherwise the person updates the way they installed it.
    pub can_install: bool,
    /// This build can't tell who made a release (it has no release key), so it only downloads.
    pub unsigned: bool,
    /// Installed by a package, but nothing here can ask for the system password (no pkexec).
    pub no_prompt: bool,
    /// The Mac app: the person drags the downloaded one over it (ADR 0067).
    pub drag: bool,
    /// The download under way is for installing, not only for keeping.
    pub installing: bool,
    /// What the Windows installer answered to an attempt that was made before, to be told once.
    pub notice: Option<InstallerSaid>,
    pub step: UpdateStep,
    /// The title bar offers it (not skipped, not put off for later).
    pub pill: bool,
}

#[derive(Default)]
struct Now {
    offer: Option<Offer>,
    step: UpdateStep,
    /// When the background looks next; at the first chance when none.
    next: Option<Instant>,
    cancel: Option<Cancel>,
    /// The download under way is for installing.
    installing: bool,
    /// The SHA-256 the file of `UpdateStep::Ready` checked out with, checked again right before installing.
    ready_sha256: Option<String>,
    /// What the Windows installer answered to an attempt that is on record.
    answer: Option<Answer>,
    /// The window told the person that answer.
    told: bool,
    /// The record is being looked at.
    looking: bool,
    /// The attempt this window made last.
    made: Option<String>,
    /// Installers kept from an earlier update have been cleared away this run.
    cleared: bool,
}

/// What the person chose about offers: the version skipped, and until when to keep quiet. Read once, not at
/// every bit of progress.
#[derive(Default)]
struct Chosen {
    skipped: Option<String>,
    quiet_until: u64,
}

/// The updater and where it is.
pub(super) struct Updates {
    updater: Option<Arc<Updater>>,
    now: Mutex<Now>,
    chosen: Mutex<Chosen>,
    /// The system's installer can be run here (looked for once, not at every bit of progress).
    runs: bool,
}

/// The input of the copy that finishes a Windows update: held until this process ends, which is how that copy
/// knows the program's files are free. Never dropped.
static FINISHER: Mutex<Option<std::process::ChildStdin>> = Mutex::new(None);

impl Updates {
    pub(super) fn new(updater: Option<Updater>, store: &crate::store::Store) -> Self {
        let chosen = Chosen {
            skipped: store.setting(SKIPPED).ok().flatten(),
            quiet_until: store.setting(QUIET_UNTIL).ok().flatten().unwrap_or(0),
        };
        let runs = updater
            .as_ref()
            .is_some_and(|u| installer(u.install(), Path::new("x"), &|p: &Path| p.exists()).is_some());
        Self { updater: updater.map(Arc::new), now: Mutex::default(), chosen: Mutex::new(chosen), runs }
    }
}

/// The organisation updates this copy when its policy turns updates off (an `updates.check` of false from managed
/// policy; a recommended one only starts them off, ADR 0063) or it was installed for everyone on the computer. Any other policy leaves updates as they are.
fn managed(updates_off: bool, install: Install) -> bool {
    updates_off || install == Install::Msi
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Core {
    fn updates_allowed(&self) -> bool {
        self.updates.updater.is_some() && !self.updates_managed() && self.settings.bool(CHECK)
    }

    /// Whether the organisation updates this copy, so the built-in updater stays off (ADR 0021 R11).
    fn updates_managed(&self) -> bool {
        let install = self.updates.updater.as_ref().map_or(Install::Other, |u| u.install());
        let check = self.settings.get(CHECK);
        managed(check.locked && !check.as_bool(), install)
    }

    /// What the window shows about updates.
    #[must_use]
    pub fn update_view(&self) -> UpdateView {
        let now = lock(&self.updates.now);
        let mut view = UpdateView {
            allowed: self.updates_allowed(),
            managed: self.updates_managed(),
            current: env!("CARGO_PKG_VERSION").to_string(),
            step: now.step.clone(),
            installing: now.installing,
            notice: now.answer.as_ref().filter(|_| !now.told).and_then(|a| a.said),
            ..UpdateView::default()
        };
        let Some(offer) = &now.offer else { return view };
        let version = offer.version.to_string();
        let (skipped, quiet) = {
            let chosen = lock(&self.updates.chosen);
            (chosen.skipped.as_ref().is_some_and(|v| *v == version), unix_now() < chosen.quiet_until)
        };
        let (install, signed) =
            self.updates.updater.as_ref().map_or((Install::Other, false), |u| (u.install(), u.signed()));
        view.pill = view.allowed
            && !skipped
            && !quiet
            && !matches!(view.step, UpdateStep::Close | UpdateStep::Installed);
        view.notes = offer.notes.clone();
        if let Some(file) = &offer.file {
            view.file.clone_from(&file.name);
            view.size = file.size;
            let installable = self.updates.runs;
            view.drag = install == Install::Mac;
            // On a Mac, and from a Flatpak, the download is what gets installed, by hand: it is told unchecked as
            // well.
            view.unsigned = (installable || view.drag || install == Install::Flatpak) && !signed;
            view.can_install = installable && signed;
            view.no_prompt = !installable && matches!(install, Install::Deb | Install::Rpm);
        }
        view.version = version;
        view
    }

    /// Looks for a newer version. `by_hand`: the person asked, so what happens is shown, failures too; the
    /// background looks quietly.
    pub fn check_updates(&self, by_hand: bool) {
        let (Some(updater), Ok(core)) = (self.updates.updater.clone(), self.arc()) else { return };
        if !self.updates_allowed() {
            return;
        }
        {
            let mut now = lock(&self.updates.now);
            if matches!(
                now.step,
                UpdateStep::Checking
                    | UpdateStep::Downloading { .. }
                    | UpdateStep::Ready(_)
                    | UpdateStep::Installing
                    | UpdateStep::Close
                    | UpdateStep::Installed
            ) {
                return;
            }
            now.next = Some(Instant::now() + EVERY);
            if by_hand {
                now.step = UpdateStep::Checking;
            }
        }
        if by_hand {
            self.tell(Event::Update);
        }
        self.runtime.spawn(async move {
            let found = updater.check().await;
            {
                let mut now = lock(&core.updates.now);
                let step = match &found {
                    Ok(None) if by_hand => UpdateStep::Newest,
                    Err(e) if by_hand => UpdateStep::Failed(e.to_string()),
                    _ => UpdateStep::Idle,
                };
                match found {
                    Ok(offer) => now.offer = offer,
                    Err(_) => now.next = Some(Instant::now() + RETRY),
                }
                if by_hand || now.step == UpdateStep::Idle {
                    now.step = step;
                }
            }
            core.tell(Event::Update);
        });
    }

    /// Called now and then: looks for a new version once a day, and each time for what the Windows installer
    /// answered.
    pub(super) fn updates_due(&self) {
        self.look_for_answers();
        let due = lock(&self.updates.now).next.is_none_or(|at| Instant::now() >= at);
        if due && self.updates_allowed() {
            self.check_updates(false);
        }
    }

    /// The attempts to update on Windows that this profile has on record.
    fn attempts(&self) -> Attempts {
        Attempts::new(self.store.clone(), self.profile.join("updates"))
    }

    /// Looks for what the Windows installer answered to an attempt nobody was told about yet. Not only at the start:
    /// this window may have been open before the installer ended, and it is the one that is brought forward then. The
    /// first time, installers kept from an update that has happened since are cleared away.
    fn look_for_answers(&self) {
        let Ok(core) = self.arc() else { return };
        let (told, made, clear) = {
            let mut now = lock(&self.updates.now);
            // One at a time: the next one once the person was told this one.
            if now.looking || (now.answer.is_some() && !now.told) {
                return;
            }
            now.looking = true;
            // Not while an install is being fetched into that folder.
            let busy = matches!(
                now.step,
                UpdateStep::Downloading { .. }
                    | UpdateStep::Ready(_)
                    | UpdateStep::Installing
                    | UpdateStep::Close
                    | UpdateStep::Installed
            );
            let clear = !now.cleared && !busy;
            now.cleared |= clear;
            (now.answer.clone(), now.made.clone(), clear)
        };
        self.runtime.spawn_blocking(move || {
            let attempts = core.attempts();
            let found = next_to_tell(&attempts, told.as_ref(), made.as_deref());
            if clear && let Err(e) = attempts.clear() {
                log::warn!("what earlier updates left couldn't be cleared away: {e}");
            }
            let changed = {
                let mut now = lock(&core.updates.now);
                now.looking = false;
                match found {
                    Ok((answer, in_vain)) => {
                        // This window stayed open, and is the version it was: it can be updated again.
                        let again = in_vain && now.step == UpdateStep::Close;
                        if again {
                            now.step = UpdateStep::Idle;
                        }
                        now.answer = answer;
                        now.told = false;
                        again || now.answer.is_some()
                    }
                    // What was told stays told; both are tried again at the next beat.
                    Err(e) => {
                        log::warn!("what the Windows installer answered couldn't be looked for: {e}");
                        false
                    }
                }
            };
            if changed {
                core.tell(Event::Update);
            }
        });
    }

    /// Downloads the offered file and checks it. With `install`, it then waits (`UpdateStep::Ready`) for the
    /// window to say Shellglow may close (`install_ready`); without, it is kept in the Downloads folder.
    pub fn download_update(&self, install: bool) {
        let (Some(updater), Ok(core)) = (self.updates.updater.clone(), self.arc()) else { return };
        let cancel = Cancel::new();
        let offer = {
            let mut now = lock(&self.updates.now);
            let busy = matches!(
                now.step,
                UpdateStep::Checking
                    | UpdateStep::Downloading { .. }
                    | UpdateStep::Ready(_)
                    | UpdateStep::Installing
                    | UpdateStep::Close
                    | UpdateStep::Installed
            );
            // Only a release this build can vouch for is installed from here.
            let may = !install || updater.signed();
            let Some(offer) = now.offer.clone().filter(|o| o.file.is_some() && !busy && may) else { return };
            now.step = UpdateStep::Downloading { done: 0, total: offer.file.as_ref().map_or(0, |f| f.size) };
            now.cancel = Some(cancel.clone());
            now.installing = install;
            offer
        };
        self.tell(Event::Update);
        let kept = self.profile.join("updates");
        let folder = if install { kept } else { dirs::download_dir().unwrap_or(kept) };
        self.runtime.spawn(async move {
            let told = Mutex::new(Instant::now());
            let progress = |done: u64, total: u64| {
                lock(&core.updates.now).step = UpdateStep::Downloading { done, total };
                let mut last = lock(&told);
                if last.elapsed() >= PROGRESS_EVERY || done == total {
                    *last = Instant::now();
                    core.tell(Event::Update);
                }
            };
            let got = updater.download(&offer, &folder, &progress, &cancel).await;
            let mut sha256 = None;
            let step = match got {
                // Cancelled at the last moment: nothing is installed.
                _ if cancel.is_cancelled() => UpdateStep::Idle,
                Ok(got) if install => {
                    sha256 = Some(got.sha256);
                    UpdateStep::Ready(got.path)
                }
                Ok(got) => UpdateStep::Saved(got.path),
                Err(Error::Cancelled) => UpdateStep::Idle,
                Err(e) => UpdateStep::Failed(e.to_string()),
            };
            {
                let mut now = lock(&core.updates.now);
                now.step = step;
                now.ready_sha256 = sha256;
                now.cancel = None;
                now.installing &= matches!(now.step, UpdateStep::Ready(_));
            }
            core.tell(Event::Update);
        });
    }

    /// The person let Shellglow close: the downloaded update is installed.
    pub fn install_ready(&self) {
        let (Some(updater), Ok(core)) = (self.updates.updater.clone(), self.arc()) else { return };
        let (file, sha256) = {
            let mut now = lock(&self.updates.now);
            let UpdateStep::Ready(file) = &now.step else { return };
            let file = file.clone();
            // Nothing checked, nothing installed.
            let Some(sha256) = now.ready_sha256.take() else { return };
            now.step = UpdateStep::Installing;
            (file, sha256)
        };
        self.tell(Event::Update);
        self.runtime.spawn(async move {
            let step = core.install_update(updater.install(), &file, &sha256).await;
            {
                let mut now = lock(&core.updates.now);
                now.step = step;
                now.installing = false;
            }
            core.tell(Event::Update);
        });
    }

    /// The update was installed, but the window stays open for the sessions opened meanwhile.
    pub fn update_installed(&self) {
        let mut now = lock(&self.updates.now);
        if now.step == UpdateStep::Close {
            now.step = UpdateStep::Installed;
        }
    }

    /// The window told what the installer answered. Only now does it go off the record.
    pub fn forget_update_notice(&self) {
        {
            let mut now = lock(&self.updates.now);
            if now.answer.is_none() || now.told {
                return;
            }
            now.told = true;
        }
        self.look_for_answers();
    }

    /// The person wants to keep working: the downloaded update waits for another time (the checked file stays,
    /// so installing later doesn't fetch it again).
    pub fn hold_update(&self) {
        let held = {
            let mut now = lock(&self.updates.now);
            let ready = matches!(now.step, UpdateStep::Ready(_));
            if ready {
                now.step = UpdateStep::Idle;
                now.installing = false;
                now.ready_sha256 = None;
            }
            ready
        };
        if held {
            self.tell(Event::Update);
        }
    }

    /// Installs `file`, once it is shown to still be the file that checked out as `sha256`: it waited on disk
    /// since then, and some installers (rpm's) don't check signatures themselves.
    async fn install_update(&self, install: Install, file: &Path, sha256: &str) -> UpdateStep {
        if let Err(e) = crate::update::unchanged(file, sha256).await {
            return UpdateStep::Failed(e.to_string());
        }
        let Some((program, args)) = installer(install, file, &|p: &Path| p.exists()) else {
            return UpdateStep::Saved(file.to_path_buf());
        };
        let started = if matches!(install, Install::Msi | Install::MsiUser) {
            self.hand_over(file).await
        } else {
            run_installer(&program, &args).await
        };
        match started {
            Ok(()) => UpdateStep::Close,
            // The person said no to the password prompt: back to the offer.
            Err(Error::Cancelled) => UpdateStep::Idle,
            Err(e) => UpdateStep::Failed(e.to_string()),
        }
    }

    /// Leaves the update to a copy of Shellglow that installs it once this one has closed. The attempt is on record
    /// from before that copy runs, so whichever window is open when it is done can tell how it went.
    async fn hand_over(&self, file: &Path) -> Result<()> {
        let attempts = self.attempts();
        let attempt = attempts.begin(unix_now())?;
        lock(&self.updates.now).made = Some(attempt.clone());
        let started = start_finisher(&attempt, file).await;
        if started.is_err()
            && let Err(e) = attempts.forget(&attempt)
        {
            log::warn!("an update that didn't start stays on record for a day: {e}");
        }
        started
    }

    /// Stops a download, or lets go of one that waits to be installed.
    pub fn cancel_update(&self) {
        if let Some(cancel) = lock(&self.updates.now).cancel.take() {
            cancel.cancel();
        }
        self.hold_update();
    }

    /// Never offers this version again; a newer one is offered as usual.
    pub fn skip_update(&self) -> Result<()> {
        let version = lock(&self.updates.now).offer.as_ref().map(|o| o.version.to_string());
        if let Some(version) = version {
            self.store.set_setting(SKIPPED, &version)?;
            lock(&self.updates.chosen).skipped = Some(version);
        }
        self.forget_update_step();
        Ok(())
    }

    /// Keeps the offer out of the title bar for a day.
    pub fn update_later(&self) -> Result<()> {
        let until = unix_now() + LATER;
        self.store.set_setting(QUIET_UNTIL, &until)?;
        lock(&self.updates.chosen).quiet_until = until;
        self.forget_update_step();
        Ok(())
    }

    /// Shows a made-up offer, for pictures of the window.
    pub fn update_example(&self) {
        lock(&self.updates.now).offer = Some(Offer::example());
    }

    /// A finished or failed step isn't shown again once the window was closed.
    pub fn forget_update_step(&self) {
        let mut now = lock(&self.updates.now);
        if matches!(now.step, UpdateStep::Newest | UpdateStep::Saved(_) | UpdateStep::Failed(_)) {
            now.step = UpdateStep::Idle;
        }
    }
}

/// The next answer the person should hear, after the one that was `told`; and whether the attempt this window `made` was
/// among those looked at and installed nothing. Answers with nothing to say go off the record at once.
fn next_to_tell(
    attempts: &Attempts,
    told: Option<&Answer>,
    made: Option<&str>,
) -> Result<(Option<Answer>, bool)> {
    if let Some(told) = told {
        attempts.done(told)?;
    }
    let mut in_vain = false;
    while let Some(answer) = attempts.next(unix_now())? {
        in_vain |= made.is_some_and(|made| answer.installed_nothing(made));
        if answer.said.is_some() {
            return Ok((Some(answer), in_vain));
        }
        attempts.done(&answer)?;
    }
    Ok((None, in_vain))
}

/// Starts what installs an update on Windows. The installer replaces the running program, so a copy of Shellglow kept
/// beside the downloaded file runs it once this one has closed, and then opens Shellglow again
/// (`update::finish_update`).
async fn start_finisher(attempt: &str, file: &Path) -> Result<()> {
    let me = std::env::current_exe()?;
    let folder = file.parent().ok_or_else(|| Error::NotFound("the installer's folder".into()))?;
    let helper = folder.join(helper_of(attempt));
    tokio::fs::copy(&me, &helper).await?;
    let update = Finish {
        attempt: attempt.into(),
        file: file.into(),
        then: me,
        // The profile options this copy was started with go along, so the new one opens the same profile.
        started_with: crate::cli::kept_options(std::env::args_os().skip(1)),
    };
    let mut child = std::process::Command::new(&helper)
        .args(update.into_args())
        .current_dir(folder)
        // Its input stays open as long as this process runs: that is how it knows when to start.
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| Error::Unsupported(format!("the installer didn't start: {e}")))?;
    *lock(&FINISHER) = child.stdin.take();
    Ok(())
}

/// Starts the installer on Linux: the package manager asks for the system password and installs while Shellglow waits;
/// then Shellglow opens again once this copy has ended, with the same arguments.
async fn run_installer(program: &Path, args: &[std::ffi::OsString]) -> Result<()> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let status =
        command.status().await.map_err(|e| Error::Unsupported(format!("the installer didn't start: {e}")))?;
    // zypper answers these when it installed and has something to add: updates remain (100, 101), a restart
    // is advised (102), a repository or a package's script had a problem (106, 107).
    let zypper = args.iter().any(|a| a == "/usr/bin/zypper");
    let done = status.success() || (zypper && matches!(status.code(), Some(100..=102 | 106 | 107)));
    if !done {
        return Err(match status.code() {
            // pkexec: the person said no.
            Some(126) => Error::Cancelled,
            Some(127) => Error::Unsupported(
                "nothing on this desktop can ask for the system password (a polkit agent); update with the package manager".into(),
            ),
            code => Error::Unsupported(format!("the package manager stopped ({})", code.unwrap_or(-1))),
        });
    }
    Ok(())
}

/// Called by the window as it closes for an update installed on Linux: the new version opens once this copy
/// has ended (so the two never share the profile or the AI socket), with the same profile options. Not
/// called when the person keeps working instead, so a later ordinary close doesn't reopen Shellglow.
pub fn reopen_after_update() -> Result<()> {
    if cfg!(windows) {
        // The copy that ran the installer opens it.
        return Ok(());
    }
    let mut command = std::process::Command::new("/bin/sh");
    command
        .args([
            "-c",
            r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; shift; exec /usr/bin/shellglow "$@""#,
            "sh",
        ])
        .arg(std::process::id().to_string())
        .args(crate::cli::kept_options(std::env::args_os().skip(1)))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command.spawn().map_err(|e| Error::Unsupported(format!("Shellglow couldn't open again: {e}")))?;
    Ok(())
}

/// The updater for this copy of Shellglow, reaching GitHub through `web`.
pub(super) fn real(web: Arc<dyn crate::update::Web>) -> Option<Updater> {
    Updater::new(web, env!("CARGO_PKG_REPOSITORY"), env!("CARGO_PKG_VERSION"), Install::here()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::SystemClock;
    use crate::engine::Parts;
    use crate::secrets::MemoryKeychain;
    use crate::store::Store;
    use crate::update::{Chunks, Fetched, INSTALLER_RESULT, Runtime, Web, result_of};

    /// GitHub with one release, 9.0.0, that has nothing for any computer.
    struct OneRelease;

    struct Once(Option<Vec<u8>>);

    impl Chunks for Once {
        fn next(&mut self) -> crate::fs::BoxFuture<'_, Result<Vec<u8>>> {
            let next = self.0.take().unwrap_or_default();
            Box::pin(async move { Ok(next) })
        }
    }

    impl Web for OneRelease {
        fn get<'a>(
            &'a self,
            _host: &'a str,
            target: &'a str,
            _accept: &'a str,
        ) -> crate::fs::BoxFuture<'a, Result<Fetched>> {
            let found = target.ends_with("/releases/latest");
            let body = br#"{"tag_name":"v9.0.0","body":"- Better","assets":[]}"#.to_vec();
            Box::pin(async move {
                Ok(Fetched {
                    status: if found { 200 } else { 404 },
                    location: None,
                    length: None,
                    body: Box::new(Once(Some(body))),
                })
            })
        }
    }

    fn core(web: Option<Arc<dyn Web>>) -> Arc<Core> {
        // Its own folder: the first check clears the profile's "updates" folder.
        window(web, &Store::memory().unwrap(), &new_profile())
    }

    fn new_profile() -> PathBuf {
        std::env::temp_dir().join("shellglow-update-test").join(crate::model::new_id())
    }

    /// A Shellglow on this profile.
    fn window(web: Option<Arc<dyn Web>>, store: &Store, profile: &Path) -> Arc<Core> {
        Core::new(Parts {
            store: store.clone(),
            policy: Default::default(),
            keychain: Arc::new(MemoryKeychain::new()),
            vault: crate::secrets::VaultPlace::pretend(
                std::env::temp_dir().join("shellglow-vault-test").join(crate::model::new_id()),
            ),
            runner: Arc::new(crate::secrets::NoRunner),
            dialer: Arc::new(crate::session::net::Tcp::default()),
            clock: Arc::new(SystemClock::new()),
            profile: profile.into(),
            claims: None,
            tell: Arc::new(|_| {}),
            runtime: tokio::runtime::Handle::current(),
            web,
            passbolt: None,
            keepassxc: None,
            knock: None,
        })
        .unwrap()
    }

    async fn settled(c: &Core) -> UpdateView {
        until(c, |v| v.step != UpdateStep::Checking).await
    }

    async fn until(c: &Core, done: impl Fn(&UpdateView) -> bool) -> UpdateView {
        for _ in 0..200 {
            let view = c.update_view();
            if done(&view) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        c.update_view()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_newer_version_is_offered_until_it_is_skipped_or_put_off() {
        let c = core(Some(Arc::new(OneRelease)));
        assert!(c.update_view().allowed);
        c.check_updates(true);
        let view = settled(&c).await;
        assert_eq!(view.version, "9.0.0");
        assert!(view.pill);
        assert_eq!(view.file, "", "nothing in it fits");
        assert!(!view.can_install);
        assert_eq!(view.notes.len(), 1);
        // Nothing to download: asking does nothing.
        c.download_update(true);
        assert_eq!(c.update_view().step, UpdateStep::Idle);
        c.skip_update().unwrap();
        let view = c.update_view();
        assert!(!view.pill, "a skipped version isn't offered again");
        assert_eq!(view.version, "9.0.0", "but About still says it is there");

        let c = core(Some(Arc::new(OneRelease)));
        c.check_updates(false);
        assert_eq!(c.update_view().step, UpdateStep::Idle, "looking quietly shows nothing");
        assert_eq!(until(&c, |v| !v.version.is_empty()).await.version, "9.0.0");
        c.update_later().unwrap();
        assert!(!c.update_view().pill);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_looked_for_when_it_is_turned_off_or_there_is_nowhere_to_look() {
        let c = core(Some(Arc::new(OneRelease)));
        c.change_setting(CHECK, shellglow_policy::Value::Bool(false)).unwrap();
        assert!(!c.update_view().allowed);
        c.check_updates(true);
        c.updates_due();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            c.update_view(),
            UpdateView { current: env!("CARGO_PKG_VERSION").into(), ..UpdateView::default() }
        );
        let c = core(None);
        assert!(!c.update_view().allowed);
        c.check_updates(true);
        assert_eq!(c.update_view().step, UpdateStep::Idle);
    }

    #[test]
    fn the_organisation_updates_a_managed_or_machine_wide_copy() {
        // Each condition alone turns the updater off; a per-user install with updates on checks as before.
        assert!(managed(true, Install::MsiUser));
        assert!(managed(true, Install::Other));
        assert!(managed(false, Install::Msi));
        assert!(!managed(false, Install::MsiUser));
        assert!(!managed(false, Install::Other));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn only_a_policy_that_turns_updates_off_stops_the_updater() {
        use shellglow_policy::{Layer, RawValue, Source};
        use std::collections::BTreeMap;
        struct One(Layer, &'static str, RawValue);
        impl Source for One {
            fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
                if layer == self.0 { [(self.1.to_string(), self.2.clone())].into() } else { BTreeMap::new() }
            }
        }
        let with = |policy: One| {
            Core::new(Parts {
                store: Store::memory().unwrap(),
                policy: shellglow_policy::Policy::load(&policy),
                keychain: Arc::new(MemoryKeychain::new()),
                vault: crate::secrets::VaultPlace::pretend(
                    std::env::temp_dir().join("shellglow-vault-test").join(crate::model::new_id()),
                ),
                runner: Arc::new(crate::secrets::NoRunner),
                dialer: Arc::new(crate::session::net::Tcp::default()),
                clock: Arc::new(SystemClock::new()),
                profile: std::env::temp_dir().join("shellglow-update-test").join(crate::model::new_id()),
                claims: None,
                tell: Arc::new(|_| {}),
                runtime: tokio::runtime::Handle::current(),
                web: Some(Arc::new(OneRelease)),
                passbolt: None,
                keepassxc: None,
                knock: None,
            })
            .unwrap()
        };
        // A policy about anything else, from any source, leaves updates as they are.
        for layer in Layer::ALL {
            let c = with(One(layer, "ui.theme", RawValue::Str("dark".into())));
            let view = c.update_view();
            assert!(!view.managed && view.allowed, "{layer:?}");
        }
        // Updates turned off by policy: managed, the organisation updates this copy; recommended, they start off.
        for layer in Layer::ALL {
            let c = with(One(layer, "updates.check", RawValue::Bool(false)));
            let view = c.update_view();
            assert!(view.managed == layer.is_managed() && !view.allowed, "{layer:?}");
            c.check_updates(true);
            c.updates_due();
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(c.update_view().version, "", "nothing was looked for");
            // Only a recommendation leaves them to the person.
            let on = c.change_setting("updates.check", shellglow_policy::Value::Bool(true));
            assert_eq!((on.is_ok(), c.update_view().allowed), (!layer.is_managed(), !layer.is_managed()));
        }
        // A policy that turns updates on, from any source: updates go on.
        for layer in Layer::ALL {
            let c = with(One(layer, "updates.check", RawValue::Bool(true)));
            assert!(!c.update_view().managed && c.update_view().allowed, "{layer:?}");
        }
        // No policy, a copy that wasn't installed for everyone: as before.
        let c = core(Some(Arc::new(OneRelease)));
        assert!(!c.update_view().managed && c.update_view().allowed);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn installers_kept_from_an_earlier_update_are_cleared_once() {
        let c = core(None);
        let kept = c.profile().join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("Shellglow-0.0.1-x64.msi"), b"old").unwrap();
        c.updates_due();
        for _ in 0..200 {
            if !kept.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!kept.exists());
        assert_eq!(c.update_view().step, UpdateStep::Idle, "nothing was left to tell");
        // Only the first time: a later download into it stays.
        std::fs::create_dir_all(&kept).unwrap();
        c.updates_due();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(kept.exists());
        let _ = std::fs::remove_dir_all(c.profile());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_the_windows_installer_answered_is_said_at_the_next_start() {
        let c = core(None);
        let kept = c.profile().join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join(INSTALLER_RESULT), "3010").unwrap();
        c.updates_due();
        let view = until(&c, |v| v.notice.is_some()).await;
        assert_eq!(view.notice, Some(InstallerSaid::Restart));
        assert_eq!(view.step, UpdateStep::Idle, "installed: nothing failed");
        c.forget_update_notice();
        assert_eq!(c.update_view().notice, None);
        looked(&c).await;
        assert!(!kept.join(INSTALLER_RESULT).exists());
        assert_eq!(c.update_view().notice, None, "once");
        // Nothing waits to be installed, so holding and installing do nothing.
        c.hold_update();
        c.install_ready();
        assert_eq!(c.update_view().step, UpdateStep::Idle);
        let _ = std::fs::remove_dir_all(c.profile());
    }

    /// The window looked for answers once more, and is done with it.
    async fn looked(c: &Core) {
        c.updates_due();
        for _ in 0..200 {
            if !lock(&c.updates.now).looking {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it is still looking");
    }

    fn needs(minor: u16) -> Option<InstallerSaid> {
        Some(InstallerSaid::Runtime { major: 14, minor, runtime: Runtime::X64 })
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_that_was_not_told_waits_for_the_next_window() {
        let (store, profile) = (Store::memory().unwrap(), new_profile());
        let kept = profile.join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        let attempts = Attempts::new(store.clone(), kept.clone());
        let now = unix_now();
        let (one, other) = (attempts.begin(now - 2).unwrap(), attempts.begin(now - 1).unwrap());
        std::fs::write(kept.join(result_of(&one)), "1603 14.53 x64\n").unwrap();
        std::fs::write(kept.join(result_of(&other)), "1603 14.54 x64\n").unwrap();
        // Nobody's: it is cleared away, and never told.
        std::fs::write(kept.join(result_of(&crate::model::new_id())), "1603 14.51 x64\n").unwrap();
        // The first window reads one and clears away what is left. It is closed before it showed the other.
        let first = window(None, &store, &profile);
        looked(&first).await;
        assert_eq!(first.update_view().notice, needs(53));
        assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 2, "both are kept until they are told");
        looked(&first).await;
        assert_eq!(first.update_view().notice, needs(53), "it waits for the window to say it");
        first.forget_update_notice();
        looked(&first).await;
        drop(first);
        // Started by hand: nothing told it that there was an attempt.
        let second = window(None, &store, &profile);
        looked(&second).await;
        assert_eq!(second.update_view().notice, needs(54));
        second.forget_update_notice();
        looked(&second).await;
        assert_eq!(second.update_view().notice, None);
        let third = window(None, &store, &profile);
        looked(&third).await;
        assert_eq!(third.update_view().notice, None);
        assert!(!kept.exists());
        let _ = std::fs::remove_dir_all(profile);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_window_opened_before_the_installer_ended_leaves_the_attempt_alone() {
        let (store, profile) = (Store::memory().unwrap(), new_profile());
        let kept = profile.join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        let attempt = Attempts::new(store.clone(), kept.clone()).begin(unix_now()).unwrap();
        let msi = kept.join("Shellglow-9.0.0-x64.msi");
        std::fs::write(&msi, b"new").unwrap();
        // Opened by the person while the installer runs, and closed again.
        let early = window(None, &store, &profile);
        looked(&early).await;
        assert_eq!(early.update_view().notice, None);
        assert!(msi.exists(), "the installer may still have to open it");
        drop(early);
        std::fs::write(kept.join(result_of(&attempt)), "1603 14.53 x64\n").unwrap();
        let later = window(None, &store, &profile);
        looked(&later).await;
        assert_eq!(later.update_view().notice, needs(53));
        assert!(!msi.exists());
        let _ = std::fs::remove_dir_all(profile);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_window_closed_before_it_looked_loses_nothing() {
        let (store, profile) = (Store::memory().unwrap(), new_profile());
        let kept = profile.join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        let attempt = Attempts::new(store.clone(), kept.clone()).begin(unix_now()).unwrap();
        std::fs::write(kept.join(result_of(&attempt)), "1603 14.53 x64\n").unwrap();
        drop(window(None, &store, &profile));
        let again = window(None, &store, &profile);
        looked(&again).await;
        assert_eq!(again.update_view().notice, needs(53));
        let _ = std::fs::remove_dir_all(profile);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_refusal_keeps_its_processor_until_a_window_tells_it() {
        // One of these is for another processor than the copy that reads it, whichever that is.
        for (left, runtime) in [("1603 14.53 x64\n", Runtime::X64), ("1603 14.53 ARM64\n", Runtime::Arm64)] {
            let (store, profile) = (Store::memory().unwrap(), new_profile());
            let kept = profile.join("updates");
            std::fs::create_dir_all(&kept).unwrap();
            let attempts = Attempts::new(store.clone(), kept.clone());
            let now = unix_now();
            let (one, other) = (attempts.begin(now - 2).unwrap(), attempts.begin(now - 1).unwrap());
            std::fs::write(kept.join(result_of(&one)), left).unwrap();
            // It failed for a reason of its own.
            std::fs::write(kept.join(result_of(&other)), "1603").unwrap();
            // Closed before it looked, then after it read the answer and before it told it.
            drop(window(None, &store, &profile));
            let early = window(None, &store, &profile);
            looked(&early).await;
            drop(early);
            let c = window(None, &store, &profile);
            looked(&c).await;
            assert_eq!(
                c.update_view().notice,
                Some(InstallerSaid::Runtime { major: 14, minor: 53, runtime })
            );
            c.forget_update_notice();
            looked(&c).await;
            assert_eq!(c.update_view().notice, Some(InstallerSaid::Failed(1603)));
            let _ = std::fs::remove_dir_all(profile);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_window_that_is_open_when_the_installer_ends_tells_its_answer() {
        let c = core(None);
        looked(&c).await;
        let kept = c.profile().join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        // Attempts of this window, which stays open: the person has something to save.
        for (left, notice, step) in [
            ("1603 14.53 x64\n", needs(53), UpdateStep::Idle),
            ("1602", None, UpdateStep::Idle),
            ("0", None, UpdateStep::Close),
        ] {
            let attempt = c.attempts().begin(unix_now()).unwrap();
            {
                let mut now = lock(&c.updates.now);
                now.made = Some(attempt.clone());
                now.step = UpdateStep::Close;
            }
            looked(&c).await;
            assert_eq!((c.update_view().notice, c.update_view().step), (None, UpdateStep::Close));
            std::fs::write(kept.join(result_of(&attempt)), left).unwrap();
            looked(&c).await;
            let view = c.update_view();
            assert_eq!((view.notice, view.step), (notice, step), "{left:?}");
            c.forget_update_notice();
            looked(&c).await;
            assert!(!kept.join(result_of(&attempt)).exists());
        }
        // The answer to another window's attempt says nothing about the one this window makes.
        let other = c.attempts().begin(unix_now()).unwrap();
        std::fs::write(kept.join(result_of(&other)), "1618").unwrap();
        looked(&c).await;
        let view = c.update_view();
        assert_eq!((view.notice, view.step), (Some(InstallerSaid::Busy), UpdateStep::Close));
        let _ = std::fs::remove_dir_all(c.profile());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_attempt_that_never_ran_is_not_waited_for() {
        let c = core(None);
        let nowhere = c.profile().join("nowhere").join("Shellglow-9.0.0-x64.msi");
        assert!(c.hand_over(&nowhere).await.is_err());
        assert!(lock(&c.updates.now).made.is_some(), "it was on record before anything was started");
        assert!(c.store.settings_under("updates.attempt.").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(c.profile());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_changed_after_its_check_is_not_installed() {
        use sha2::{Digest, Sha256};
        let c = core(None);
        let kept = c.profile().join("updates");
        std::fs::create_dir_all(&kept).unwrap();
        let file = kept.join("Shellglow-9.0.0-x64.msi");
        std::fs::write(&file, b"checked").unwrap();
        let sha256 = crate::tools::hex(&Sha256::digest(b"checked"));
        // Unchanged: on to the installer (none for this kind of install, so it is kept).
        assert_eq!(c.install_update(Install::Other, &file, &sha256).await, UpdateStep::Saved(file.clone()));
        // Swapped while it waited: refused before any installer runs.
        std::fs::write(&file, b"swapped").unwrap();
        assert!(matches!(c.install_update(Install::Other, &file, &sha256).await, UpdateStep::Failed(_)));
        let _ = std::fs::remove_dir_all(c.profile());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_check_by_hand_says_when_this_is_the_newest() {
        struct NoRelease;
        impl Web for NoRelease {
            fn get<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
                _: &'a str,
            ) -> crate::fs::BoxFuture<'a, Result<Fetched>> {
                Box::pin(async {
                    Ok(Fetched { status: 404, location: None, length: None, body: Box::new(Once(None)) })
                })
            }
        }
        let c = core(Some(Arc::new(NoRelease)));
        c.check_updates(true);
        assert_eq!(settled(&c).await.step, UpdateStep::Newest);
        c.forget_update_step();
        assert_eq!(c.update_view().step, UpdateStep::Idle);
    }
}
