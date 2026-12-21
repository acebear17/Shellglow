// SPDX-License-Identifier: GPL-3.0-only
//! The engine: one object the window and the AI server both talk to.

mod ai;
mod ai_view;
mod assist;
pub mod batch;
mod desktop;
mod files;
mod key_files;
mod keys;
mod logins;
mod online;
mod openssh;
#[cfg(test)]
mod policy_tests;
mod transfers;
mod update;
mod vault;
mod work;

pub use ai::AiTerminal;
pub use assist::LOCAL as ASSIST_LOCAL;
pub use keys::ShortcutChange;
pub use online::{CHECK as CHECK_HOSTS, HIDE_OFFLINE};
pub use openssh::SOURCE as OPENSSH_SOURCE;
pub use update::{UpdateStep, UpdateView, reopen_after_update};
pub use work::{Opened, Preview};

pub use desktop::{Client, host_keys};

use crate::access::{ApprovalQueue, Clock, Gate, SystemClock};
use crate::fs::BoxFuture;
use crate::live::{Live, Notice, State, lock};
use crate::model::{Group, Host, Id, Identity, Key, Macro, Options, Protocol, Proxy, Snippet, new_id};
use crate::scrollback::Scrollback;
use crate::secret::{Secret, SecretRef};
use crate::secrets::{
    Bitwarden, BitwardenAccount, CommandRunner, KeePassXc, Keychain, KeychainVault, OnePassword, Passbolt,
    PassboltAccount, ProtonPass, ProviderStatus, Secrets, SecretsOptions, SystemRunner, VaultFile,
    VaultPlace, VaultStatus,
};
use crate::servers::Servers;
use crate::session::folder::{self, Place};
use crate::session::local::{self, Program};
use crate::session::net::{AnyStream, Dialer, Proxy as NetProxy, Tcp};
use crate::session::ssh::{self, Agent, Env, HostKeyPolicy, KeyMaterial, ShellRequest, Ssh, Target};
use crate::session::{Answer, Link, Prompter, Question, backoff, plain, serial};
use crate::settings::Settings;
use crate::store::Store;
use crate::terminal::highlight::profiles;
use crate::terminal::{Cursor, TermOptions};
use crate::transfer::queue::{EditManager, TransferQueue, UnsentEdits};
use crate::tunnel::Running;
use crate::workspace::Visit;
use crate::{Error, Result, hosts};
use shellglow_policy::Policy;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

pub use work::{command_on_line, date_time};

/// Longest wait for a new connection: 60 000 ms.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest wait when bringing a connection back: 36 000 ms.
pub const RECONNECT_TIMEOUT: Duration = Duration::from_secs(36);

/// Something the window should react to.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Session(Id, Notice),
    /// A question waits in [`Core::questions`].
    Ask(u64),
    /// Saved things changed: lists should be read again.
    Saved,
    Forwards,
    Monitor(Id),
    Log(Id, String),
    /// A session asked for untrusted X11 forwarding, which couldn't be set up: nothing is forwarded.
    X11Refused(Id, crate::session::x11::NoUntrusted),
    /// One X11 program of a session was turned away; the session's other X11 programs are not affected.
    X11ProgramRefused(Id, crate::session::x11::NoUntrusted),
    /// The server of a session refused to forward X11: that terminal has none.
    X11ServerRefused(Id),
    /// What the host runs when connected didn't run in this session, and why.
    NotRun(Id, NotRun),
    Toast(Toast),
    Locked,
    /// Something about a new version changed: [`Core::update_view`] should be read again.
    Update,
    /// An AI program opened this session: it is shown as a tab.
    Opened(Id),
    /// An AI program closed this session: its tab goes.
    Closed(Id),
    /// A branding picture was fetched, or failed to be (ADR 0005 B2): the window dresses itself again.
    Branding,
    /// Whether saved hosts answer changed, or was checked again: [`Core::host_reach`] (ADR 0028).
    Reach,
    /// The organisation's highlighting profiles changed: [`Core::highlight_profiles`] (ADR 0054).
    Highlighting,
    /// Something about [`Core::servers`] changed without being asked for.
    Servers(crate::servers::Change),
    /// `true`: AI use was stopped, but that couldn't be written down, so it could be on again after a restart.
    /// It is tried again; `false` once it is written.
    StopsUnsaved(bool),
    /// `true`: changes to the transfers wait to be written to the queue's file (a full disk). They are tried
    /// again; `false` once all of them are there.
    TransfersUnsaved(bool),
    /// Transfers that were not over when Shellglow last closed came back, this many. They wait, interrupted or
    /// paused, until a person goes on with them.
    TransfersRestored(usize),
    /// External editing sessions changed (e.g. recovered at startup).
    Edits,
}

/// How long a password manager's value is kept: the person's choice, within the organisation's limit.
pub(crate) fn provider_cache(settings: &Settings) -> u32 {
    let own = settings.int("vault.provider_cache_seconds");
    let most = settings.int("vault.max_cache_seconds");
    u32::try_from(own.min(most).max(0)).unwrap_or(0)
}

/// Branding pictures: the policy that says where each is, and the one with its SHA-256 (ADR 0005 B1, B2).
pub const LOGOS: [(&str, &str); 3] = [
    ("branding.logo_path", "branding.logo_sha256"),
    ("branding.splash_logo_path", "branding.splash_logo_sha256"),
    ("branding.about_logo_path", "branding.about_logo_sha256"),
];

/// Why a host's "Run when connected" didn't run. The words are the window's to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRun {
    SnippetsOff(String),
    MacrosOff(String),
    /// It was removed since it was chosen.
    SnippetGone,
    MacroGone,
    /// It asks for these, and nobody may be there to answer.
    Asks {
        snippet: String,
        variables: Vec<String>,
    },
    /// A variable that can't be filled in for this server, or a macro that couldn't be played.
    Refused {
        name: String,
        why: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toast {
    Done(String),
    Warning(String),
    Error(String),
    /// Something an AI program's download left behind, and where. The words are the window's to say, and the
    /// place is kept as the system names it, which need not be text.
    LeftBehind {
        /// The download itself, unfinished; otherwise what took its name and couldn't be given it back.
        partial: bool,
        at: PathBuf,
    },
}

/// How a [`Toast::Warning`] starts when something took the name of a download an AI program had cancelled,
/// couldn't be given the name back, and was left beside it instead; where it was left follows. The words are
/// found by this, to be said in the person's language.
pub const LEFT_BESIDE: &str = "what took the name of a cancelled download couldn't go back to it, and is at ";
/// How a [`Toast::Warning`] starts when what an AI program had fetched of a download that didn't finish
/// couldn't be removed; where it is follows. Found and said in the person's language like [`LEFT_BESIDE`].
pub const LEFT_PARTIAL: &str =
    "what was fetched of a download that didn't finish couldn't be removed, and is at ";
/// Why a sign-in someone asked to keep wasn't kept: while it connected, its host was edited to reach another
/// server or to sign in another way, and what the person gave it stays. Said in their language (`plain-words.slint`).
pub const CHANGED_WHILE_CONNECTING: &str =
    "the host was changed while it was connecting, so the sign-in wasn't kept";

fn changed_while_connecting() -> Error {
    Error::Invalid(CHANGED_WHILE_CONNECTING.into())
}

type Tell = Arc<dyn Fn(Event) + Send + Sync>;

/// A question from a connection, waiting for the person.
#[derive(Clone, Debug)]
pub struct Pending {
    pub id: u64,
    pub session: Id,
    pub question: Question,
    /// The saved host the connection is for, when there is one.
    pub host: Option<Id>,
    /// Logins kept in password managers for the host a sign-in is for, found after it was asked (ADR 0025).
    pub logins: Vec<crate::secrets::Login>,
    /// The password managers that couldn't say, because their database is locked (KeePassXC, ADR 0031): the
    /// sign-in says so, quietly.
    pub locked: Vec<&'static str>,
}

/// The parts that come from outside. Tests give their own.
pub struct Parts {
    pub store: Store,
    pub policy: Policy,
    /// Where earlier versions kept secrets: read only to move them into the vault (ADR 0020 D10).
    pub keychain: Arc<dyn Keychain>,
    /// The vault file and what ties it to the account (ADR 0020).
    pub vault: VaultPlace,
    /// Runs password managers' own programs.
    pub runner: Arc<dyn CommandRunner>,
    pub dialer: Arc<dyn Dialer>,
    pub clock: Arc<dyn Clock>,
    pub profile: PathBuf,
    /// Where transfers hold their destinations against other Shellglow processes (one folder for the account,
    /// whatever the profile); none in tests and pictures.
    pub claims: Option<PathBuf>,
    pub tell: Tell,
    pub runtime: Handle,
    /// Where new versions are looked for (ADR 0019); none in tests and pictures, which never look.
    pub web: Option<Arc<dyn crate::update::Web>>,
    /// How Passbolt's server is reached (ADR 0023); none in tests and pictures, which never reach one.
    pub passbolt: Option<Arc<dyn crate::secrets::PassboltWeb>>,
    /// How a running KeePassXC is reached (ADR 0031); none in tests and pictures, which never reach one.
    pub keepassxc: Option<Arc<dyn crate::secrets::KeePassXcLink>>,
    /// How saved hosts are checked (ADR 0028); none in tests and pictures, which never check.
    pub knock: Option<Arc<dyn crate::online::Knock>>,
}

impl Parts {
    /// The real ones.
    pub fn system(profile: &Path, tell: Tell, runtime: Handle) -> Result<Self> {
        Ok(Self {
            store: Store::open(&crate::legacy::database(profile)?)?,
            policy: Policy::load(&*shellglow_policy::default_source()),
            keychain: Arc::new(
                crate::secrets::OsKeychain::new("Shellglow").carrying_over(crate::legacy::KEYCHAIN),
            ),
            vault: VaultPlace::system()?,
            runner: Arc::new(SystemRunner::new(Duration::from_secs(30))),
            dialer: Arc::new(Tcp::default()),
            clock: Arc::new(SystemClock::new()),
            profile: profile.to_path_buf(),
            // One place for every process of the account, whatever its environment says.
            claims: shellglow_osbind::claims_folder().ok(),
            tell,
            passbolt: crate::secrets::HttpsWeb::new(crate::transfer::net::direct_dial(), runtime.clone())
                .ok()
                .map(|w| Arc::new(w) as Arc<dyn crate::secrets::PassboltWeb>),
            keepassxc: Some(Arc::new(crate::secrets::LocalKeePassXc::new(runtime.clone()))),
            runtime,
            web: crate::update::GitHub::new(crate::transfer::net::direct_dial())
                .ok()
                .map(|w| Arc::new(w) as Arc<dyn crate::update::Web>),
            knock: Some(Arc::new(crate::online::Tcp)),
        })
    }
}

/// Where a profile lives unless the command line says otherwise.
pub fn default_profile() -> PathBuf {
    if let Some(p) = std::env::var_os("SHELLGLOW_PROFILE") {
        return p.into();
    }
    // Portable: a data folder next to the program wins.
    if let Ok(exe) = std::env::current_exe()
        && let Some(here) = exe.parent()
    {
        let d = crate::legacy::folder(here.join("Shellglow-Data"), crate::legacy::PORTABLE);
        if d.is_dir() {
            return d;
        }
    }
    let config = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    crate::legacy::folder(config.join("Shellglow"), crate::legacy::PROFILE)
}

pub struct Core {
    me: Weak<Core>,
    pub store: Store,
    pub settings: Settings,
    pub secrets: Arc<Secrets>,
    /// The system keychain earlier versions kept secrets in, until they are moved into the vault.
    legacy: Arc<dyn Keychain>,
    /// The built-in vault as registered: everything that changes its list of names goes through this one.
    kept: Arc<KeychainVault>,
    passbolt: Arc<Passbolt>,
    /// One password manager is connected at a time: their programs keep settings of their own.
    connecting: Mutex<()>,
    /// A terminal or a view for an AI program is counted and opened in one step (ADR 0021 R14).
    pub(crate) ai_opening: Mutex<()>,
    /// Whether this profile used AI access before there were profiles, as found when this run started: kept
    /// here for as long as it couldn't be written down.
    pub(crate) ai_start: Mutex<Option<bool>>,
    /// Who is paused, or an answer kept about where programs work, couldn't be saved: tried again at the next
    /// [`Core::tick`].
    pub(crate) ai_unsaved: AtomicBool,
    /// How long after its last command a view closes where views aren't kept, in milliseconds.
    pub(crate) ai_view_idle: std::sync::atomic::AtomicU64,
    bitwarden: Arc<Bitwarden>,
    keepassxc: Arc<KeePassXc>,
    pub transfers: TransferQueue,
    /// Files opened in a program of this computer whose last save isn't on their server yet.
    pub edits: UnsentEdits,
    /// Managed external editing sessions (lifecycle, conflict resolution, queue uploads, recovery).
    pub edit_manager: EditManager,
    /// The firewall's way in for each server other computers may reach, open only while it runs (ADR 0024).
    pub firewall: Arc<crate::servers::firewall::Keeper>,
    /// The servers running on this computer (ADR 0024).
    pub servers: Arc<Servers>,
    pub runtime: Handle,
    pub approvals: Arc<ApprovalQueue>,
    dialer: Arc<dyn Dialer>,
    clock: Arc<dyn Clock>,
    profile: PathBuf,
    tell: Tell,
    sessions: Mutex<Vec<Arc<Live>>>,
    /// What the scrollback of all of them may take (ADR 0059).
    pub scrollback: Arc<Scrollback>,
    /// Remote desktops shown in a tab or pane (ADR 0038).
    desktops: Mutex<Vec<Arc<crate::desktop::Desktop>>>,
    /// Connections that files, forwards and commands share, by host.
    shared: Mutex<HashMap<Id, Ssh>>,
    /// One connection at a time is made to each host; others don't wait for it.
    making: Mutex<HashMap<Id, Arc<tokio::sync::Mutex<()>>>>,
    /// The shells of this computer, and when they were looked for.
    shells_found: Mutex<Option<(std::time::Instant, Vec<Program>)>>,
    /// In a Flatpak, whether a worker is asking the computer for its shells, and the first answer told.
    shells_asking: AtomicBool,
    shells_answered: std::sync::Condvar,
    /// The first answer took too long and an empty list was given meanwhile: the answer, when it comes, is told.
    shells_gave_up: AtomicBool,
    /// What was last found of the shells and WSL systems that local hosts open, looked for off the window's
    /// thread (ADR 0028).
    local_found: Mutex<online::LocalSeen>,
    forwards: tokio::sync::Mutex<Vec<Running>>,
    waiting: Mutex<Vec<(Pending, oneshot::Sender<Answer>)>>,
    /// Logins to link to their hosts once the sign-ins they answered work.
    links_after: Mutex<Vec<logins::LinkAfter>>,
    next: AtomicU64,
    gate: std::sync::OnceLock<Arc<Gate>>,
    /// Hosts that are not saved (quick connect).
    loose: Mutex<HashMap<Id, Host>>,
    loose_keys: Mutex<Vec<Key>>,
    /// Whether the app was locked at the last tick, so locking is told once.
    was_locked: AtomicBool,
    /// When the space for logs was last looked at by `tick`.
    logs_checked: Mutex<Option<Instant>>,
    updates: update::Updates,
    /// How pictures policy points at are fetched (ADR 0005 B2).
    web: Option<Arc<dyn crate::update::Web>>,
    /// Why a branding picture couldn't be used, by its policy key.
    branding: Mutex<BTreeMap<&'static str, String>>,
    /// The organisation's host directory, as last read well (ADR 0004 M4).
    managed: Mutex<Arc<crate::managed::Directory>>,
    /// Bumped whenever `managed` is replaced.
    managed_gen: AtomicU64,
    /// Cached host/group inventory keyed by `(store_rev, managed_gen)`.
    inventory: Mutex<Option<InventoryCache>>,
    /// The organisation's highlighting profiles (ADR 0054 §7), as last read well.
    highlighting: Mutex<Arc<Vec<profiles::Profile>>>,
    /// When the directory is next fetched; none until the first fetch is asked for.
    managed_due: Mutex<Option<Instant>>,
    /// How saved hosts are checked, and what the checks found (ADR 0028).
    knock: Option<Arc<dyn crate::online::Knock>>,
    checks: online::Checks,
    /// Suggestions and remarks in the terminal (ADR 0032).
    assist: crate::assist::Assist,
    /// Every action's keys, read from the settings at start and after each change (ADR 0033).
    shortcuts: std::sync::RwLock<Arc<crate::shortcuts::Shortcuts>>,
    /// What was turned off for good and is off, but isn't written down yet.
    unsaved_stops: Mutex<BTreeSet<&'static str>>,
}

/// Why a password wasn't kept when there is no vault yet; the window offers to make one.
pub const NO_VAULT: &str = "set a master password first";
/// The policy that says where the organisation's host directory is.
const MANAGED_SOURCE: &str = "hosts.managed_source";

/// How many opened sessions the history keeps.
const MAX_VISITS: usize = 40;

/// How often `tick` makes room for logs.
const LOG_CHECKS: Duration = Duration::from_secs(60);

/// Where the names (never the values) of saved passwords are listed.
const KEPT_SECRETS: &str = "vault.kept";

/// The setting that says where the Passbolt server is.
const PASSBOLT_ADDRESS: &str = "vault.passbolt_address";

impl Core {
    pub fn new(p: Parts) -> Result<Arc<Self>> {
        let settings = Settings::load(&p.store, p.policy)?;
        let options = SecretsOptions {
            auto_lock_minutes: vault::never_or(&settings, "vault.auto_lock_minutes", 15, 1440),
            provider_cache_seconds: provider_cache(&settings),
        };
        let runner = p.runner;
        let file = Arc::new(VaultFile::new(p.vault, p.clock.clone(), vault::vault_rules(&settings)));
        let secrets = Secrets::new(file, p.clock.clone(), options);
        let vault = Arc::new(KeychainVault::new(secrets.keychain()));
        let kept = vault.clone();
        let passbolt = Arc::new(
            Passbolt::new(p.passbolt.unwrap_or_else(|| Arc::new(crate::secrets::NoWeb)))
                .keeping(vault.clone()),
        );
        passbolt.set_address(&settings.text(PASSBOLT_ADDRESS));
        let bitwarden = Arc::new(Bitwarden::new(runner.clone()).keeping(vault.clone()));
        // Nothing is reached until it is turned on and asked (ADR 0031).
        let keepassxc = Arc::new(
            KeePassXc::new(p.keepassxc.unwrap_or_else(|| Arc::new(crate::secrets::NoKeePassXc)))
                .keeping(vault.clone()),
        );
        let secrets = secrets
            .with(vault)
            .with(Arc::new(OnePassword::new(runner.clone()).limited(
                settings.list("vault.onepassword_accounts"),
                settings.list("vault.onepassword_vaults"),
            )))
            .with(Arc::new(ProtonPass::new(runner).limited(settings.list("vault.protonpass_vaults"))))
            .with(passbolt.clone())
            .with(bitwarden.clone())
            .with(keepassxc.clone());
        secrets.choose(provider_ids(&settings));
        let was_locked = AtomicBool::new(secrets.is_locked());
        let scrollback = Arc::new(Scrollback::new(crate::scrollback::limit(&settings)));
        let parallel = usize::try_from(settings.int("sftp.max_parallel")).unwrap_or(4).max(1);
        let transfers = TransferQueue::new(parallel, p.runtime.clone());
        transfers::apply(&transfers, &settings);
        transfers.with_clock(p.clock.clone());
        if let Some(folder) = p.claims {
            transfers.claim_across(folder);
        }
        let firewall = Arc::new(crate::servers::firewall::Keeper::for_this_computer(
            p.profile.join("firewall-openings.txt"),
        ));
        let web = p.web.clone();
        // Start-up reads only the kept copy: never the network or a share.
        let managed = crate::managed::kept(&p.profile, &settings.text(MANAGED_SOURCE));
        let highlighting = profiles::kept(&p.profile, &profiles::source(&settings));
        let updates = update::Updates::new(p.web.and_then(update::real), &p.store);
        let shortcuts = crate::shortcuts::from_settings(&settings, shellglow_policy::Platform::current());
        let core = Arc::new_cyclic(|me: &Weak<Core>| {
            // Passwords typed in this run go with everything else the lock wipes, whoever locked.
            let core = me.clone();
            secrets.when_locked(move || {
                if let Some(c) = core.upgrade() {
                    c.forget_typed();
                }
            });
            let (allowed, told) = (settings.clone(), me.clone());
            let servers = Servers::new(
                firewall.clone(),
                move || crate::servers::setup::guard(&allowed),
                move |change| {
                    if let Some(c) = told.upgrade() {
                        c.tell(Event::Servers(change));
                    }
                },
            );
            let edits = UnsentEdits::new();
            let edit_manager = EditManager::new(
                p.runtime.clone(),
                transfers.clone(),
                Arc::new(crate::transfer::local::LocalFs::new()),
                p.profile.join("editing"),
                edits.clone(),
                p.clock.clone(),
            );
            Self {
                me: me.clone(),
                store: p.store,
                settings,
                secrets: Arc::new(secrets),
                legacy: p.keychain,
                kept,
                passbolt,
                connecting: Mutex::default(),
                ai_opening: Mutex::default(),
                ai_start: Mutex::default(),
                ai_unsaved: AtomicBool::new(false),
                ai_view_idle: std::sync::atomic::AtomicU64::new(ai_view::IDLE_MS),
                bitwarden,
                keepassxc,
                transfers,
                edits,
                edit_manager,
                firewall,
                servers,
                runtime: p.runtime,
                approvals: Arc::new(ApprovalQueue::new()),
                dialer: p.dialer,
                clock: p.clock,
                profile: p.profile,
                tell: p.tell,
                sessions: Mutex::default(),
                scrollback,
                shared: Mutex::default(),
                making: Mutex::default(),
                shells_found: Mutex::default(),
                shells_asking: AtomicBool::new(false),
                shells_answered: std::sync::Condvar::new(),
                shells_gave_up: AtomicBool::new(false),
                local_found: Mutex::default(),
                forwards: tokio::sync::Mutex::default(),
                waiting: Mutex::default(),
                links_after: Mutex::default(),
                next: AtomicU64::new(1),
                gate: std::sync::OnceLock::new(),
                desktops: Mutex::default(),
                loose: Mutex::default(),
                loose_keys: Mutex::default(),
                was_locked,
                logs_checked: Mutex::default(),
                updates,
                web,
                branding: Mutex::default(),
                managed: Mutex::new(Arc::new(managed)),
                managed_gen: AtomicU64::new(0),
                inventory: Mutex::default(),
                managed_due: Mutex::default(),
                highlighting: Mutex::new(Arc::new(highlighting)),
                knock: p.knock,
                checks: online::Checks::default(),
                assist: crate::assist::Assist::default(),
                shortcuts: std::sync::RwLock::new(Arc::new(shortcuts)),
                unsaved_stops: Mutex::default(),
            }
        });
        // Neither stops the app: transfers work the same without them, and only one copy of it can have them.
        let recorded = transfers::record(&core.transfers, &core.settings, &core.profile, core.clock.clone());
        if let Err(e) = recorded {
            crate::crash::note(&format!("transfers: {e}"));
        }
        core.edit_manager.set_resolver(Arc::new(transfers::Places(Arc::downgrade(&core))));
        core.edit_manager.set_locked(core.was_locked.load(Ordering::Acquire));
        let recovery_core = Arc::downgrade(&core);
        core.runtime.spawn_blocking(move || {
            if let Some(c) = recovery_core.upgrade() {
                let recovered = c.edit_manager.recover_leftovers();
                if !recovered.is_empty() {
                    c.tell(Event::Edits);
                }
            }
        });
        let me = Arc::downgrade(&core);
        core.runtime.spawn(core.scrollback.clone().watch(move || me.upgrade().map(|c| c.sessions())));
        // Whether this profile used AI access before there were profiles to choose from is decided now: before
        // anything in this run can save a rule and so look like an earlier version did (ADR 0021 R12).
        // Where that can't be written down the profile counts as a new one, which is the careful way round.
        if let Err(e) = core.settle_ai_start() {
            log::warn!("whether AI access was used before couldn't be saved: {e}");
        }
        // In a Flatpak the computer's shells are asked for now, so they are known when the window first wants them.
        if shellglow_osbind::host::sandboxed() {
            core.ask_for_shells();
        }
        Ok(core)
    }

    pub fn profile(&self) -> &Path {
        &self.profile
    }
    /// Where copies of remote files are kept while they are edited.
    #[must_use]
    pub fn editing_folder(&self) -> PathBuf {
        self.profile.join("editing")
    }
    pub fn now(&self) -> i64 {
        self.clock.unix()
    }
    pub fn tell(&self, e: Event) {
        // What went wrong is noted for a crash report (redacted there).
        match &e {
            Event::Log(_, line) => crate::crash::note(line),
            Event::Toast(Toast::Error(t) | Toast::Warning(t)) => crate::crash::note(t),
            Event::Toast(Toast::LeftBehind { partial, at }) => {
                let words = if *partial { LEFT_PARTIAL } else { LEFT_BESIDE };
                crate::crash::note(&format!("{words}{}", at.display()));
            }
            _ => {}
        }
        (self.tell)(e);
    }
    fn arc(&self) -> Result<Arc<Core>> {
        self.me.upgrade().ok_or(Error::Cancelled)
    }

    // ---- branding pictures (ADR 0005 B2) ----

    /// The kept copy of a branding picture, by its policy key (`branding.logo_path`...). Instant: start-up never
    /// waits for a network or a share.
    #[must_use]
    pub fn branding_picture(&self, key: &str) -> Option<PathBuf> {
        let (_, sha) = LOGOS.iter().find(|(k, _)| *k == key)?;
        crate::assets::kept(&self.profile, &self.settings.text(key), &self.settings.text(sha))
    }

    /// Fetches every branding picture policy points at, in the background. The window is told as each is done.
    pub fn fetch_branding(&self) {
        let Ok(core) = self.arc() else { return };
        for (key, sha) in LOGOS {
            let source = self.settings.text(key);
            if source.trim().is_empty() {
                lock(&self.branding).remove(key);
                continue;
            }
            let expected = self.settings.text(sha);
            let core = core.clone();
            self.runtime.spawn(async move {
                let got = crate::assets::fetch(&core.profile, core.web.as_deref(), &source, &expected).await;
                match got {
                    Ok(_) => {
                        lock(&core.branding).remove(key);
                    }
                    Err(e) => {
                        crate::crash::note(&format!("{key}: {e}"));
                        lock(&core.branding).insert(key, e.to_string());
                    }
                }
                core.tell(Event::Branding);
            });
        }
    }

    /// Fetch the organisation's host directory in the background, now and then every
    /// `hosts.managed_refresh_minutes`. A refused or unreachable file keeps the last good copy.
    pub fn fetch_managed(&self) {
        let source = self.settings.text(MANAGED_SOURCE);
        let every = u64::try_from(self.settings.int("hosts.managed_refresh_minutes")).unwrap_or(60).max(5);
        *lock(&self.managed_due) = Some(Instant::now() + Duration::from_secs(every * 60));
        let Ok(core) = self.arc() else { return };
        self.fetch_highlighting(&core);
        if source.trim().is_empty() {
            lock(&self.branding).remove(MANAGED_SOURCE);
            return;
        }
        self.runtime.spawn(async move {
            match crate::managed::fetch(&core.profile, core.web.as_deref(), &source).await {
                Ok(d) => {
                    lock(&core.branding).remove(MANAGED_SOURCE);
                    let changed = **lock(&core.managed) != d;
                    *lock(&core.managed) = Arc::new(d);
                    if changed {
                        core.managed_gen.fetch_add(1, Ordering::AcqRel);
                    }
                    if changed {
                        core.tell(Event::Saved);
                    }
                }
                Err(e) => {
                    crate::crash::note(&format!("{MANAGED_SOURCE}: {e}"));
                    lock(&core.branding).insert(MANAGED_SOURCE, e.to_string());
                }
            }
            core.tell(Event::Branding);
        });
    }
    /// The organisation's highlighting profiles, fetched with its hosts and kept the same way.
    fn fetch_highlighting(&self, core: &Arc<Core>) {
        let source = profiles::source(&self.settings);
        if source.is_empty() {
            lock(&self.branding).remove(profiles::SOURCE);
            return self.offer_highlighting(Vec::new());
        }
        let core = core.clone();
        self.runtime.spawn(async move {
            match profiles::fetch(&core.profile, core.web.as_deref(), &source).await {
                Ok(p) => {
                    lock(&core.branding).remove(profiles::SOURCE);
                    core.offer_highlighting(p);
                }
                Err(e) => {
                    crate::crash::note(&format!("{}: {e}", profiles::SOURCE));
                    lock(&core.branding).insert(profiles::SOURCE, e.to_string());
                }
            }
            core.tell(Event::Branding);
        });
    }
    /// Take these as the organisation's highlighting profiles, and say so when they are others than before.
    fn offer_highlighting(&self, p: Vec<profiles::Profile>) {
        let new = Arc::new(p);
        // Looked at and replaced in one go: two fetches at once can't each miss the other's change.
        let was = std::mem::replace(&mut *lock(&self.highlighting), new.clone());
        if was != new {
            self.tell(Event::Highlighting);
        }
    }
    /// Every highlighting profile on offer (ADR 0054): built-in, the organisation's and the person's own.
    #[must_use]
    pub fn highlight_profiles(&self) -> Vec<profiles::Entry> {
        let managed = lock(&self.highlighting).clone();
        let own = profiles::own(&self.store).unwrap_or_default();
        profiles::catalogue(&own, &managed, self.settings.bool(profiles::CUSTOM))
    }
    /// The organisation's host directory, as last read well.
    #[must_use]
    pub fn managed(&self) -> Arc<crate::managed::Directory> {
        lock(&self.managed).clone()
    }

    /// Branding pictures that couldn't be used, and why: shown in About → Policies, never fatal.
    #[must_use]
    pub fn branding_problems(&self) -> Vec<(String, String)> {
        lock(&self.branding).iter().map(|(k, why)| ((*k).to_string(), why.clone())).collect()
    }

    // ---- what policy allows ----

    pub fn allowed(&self, p: Protocol) -> Result<()> {
        let off = |k: &str| self.settings.bool(k);
        let blocked = match p {
            Protocol::Shell | Protocol::Wsl => off("sessions.disable_local_shell"),
            Protocol::Serial => off("sessions.disable_serial"),
            Protocol::Browser => off("sessions.disable_browser"),
            Protocol::Telnet | Protocol::Rlogin => off("sessions.disable_telnet_rlogin"),
            Protocol::Ftp => off("sessions.disable_ftp"),
            Protocol::S3 => off("sessions.disable_s3"),
            Protocol::WebDav => off("sessions.disable_webdav"),
            Protocol::AzureBlob => off("sessions.disable_azure_blob"),
            Protocol::Gcs => off("sessions.disable_gcs"),
            Protocol::Mosh => off("sessions.disable_mosh"),
            Protocol::Vnc => off("sessions.disable_vnc"),
            Protocol::Rdp => off("sessions.disable_rdp"),
            Protocol::Sftp => !self.settings.bool("sftp.enabled"),
            _ => false,
        };
        let list = self.settings.list("sessions.allowed_protocols");
        let id = if p == Protocol::Shell { "local_shell" } else { p.id() };
        let listed = !matches!(p, Protocol::Xdmcp | Protocol::File);
        if blocked || (listed && !list.iter().any(|x| x == id)) {
            return Err(Error::Denied(format!("your organisation turned {} sessions off", p.id())));
        }
        Ok(())
    }

    // ---- questions ----

    pub fn questions(&self) -> Vec<Pending> {
        lock(&self.waiting).iter().map(|(p, _)| p.clone()).collect()
    }
    pub fn answer(&self, id: u64, a: Answer) {
        let found = {
            let mut w = lock(&self.waiting);
            w.iter().position(|(p, _)| p.id == id).map(|i| w.remove(i))
        };
        if let Some((_, tx)) = found {
            let _ = tx.send(a);
        }
    }
    /// Ask the person something, as a connection does.
    #[doc(hidden)]
    pub async fn ask_for_test(&self, q: Question) -> Answer {
        self.prompter("").ask(q).await
    }
    fn prompter(&self, session: &str) -> Arc<dyn Prompter> {
        Arc::new(Asker { core: self.me.clone(), session: session.into() })
    }
    fn env(&self, session: &str) -> Env {
        Env {
            dialer: self.dialer.clone(),
            known: Arc::new(self.store.clone()),
            prompter: self.prompter(session),
            x11: Arc::new(crate::session::x11::ThisComputer),
        }
    }

    // ---- secrets ----

    /// Look a secret up off the UI thread. `Ask` gives nothing: the connection will ask.
    pub async fn secret(&self, r: &SecretRef) -> Result<Option<Secret>> {
        self.secret_until(r, Arc::new(|| false)).await
    }
    /// A secret, as [`Self::secret`] gives it, no longer waited for once `cancelled` says so.
    pub(crate) async fn secret_until(
        &self,
        r: &SecretRef,
        cancelled: logins::Cancelled,
    ) -> Result<Option<Secret>> {
        if *r == SecretRef::Ask {
            return Ok(None);
        }
        self.source_allowed(r)?;
        let (s, r) = (self.secrets.clone(), r.clone());
        tokio::task::spawn_blocking(move || s.get_until(&r, &*cancelled).map(Some))
            .await
            .map_err(|_| Error::Store("the secret could not be read".into()))?
    }
    async fn secret_opt(&self, r: Option<&SecretRef>) -> Result<Option<Secret>> {
        match r {
            Some(r) => self.secret(r).await,
            None => Ok(None),
        }
    }
    /// Whether the organisation lets the built-in vault keep passwords (ADR 0006 P5): not when it requires a
    /// password manager, or lists the ones hosts must use without it.
    fn vault_allowed(&self) -> Result<()> {
        if self.settings.bool("vault.require_external_provider") {
            return Err(Error::Denied(
                "your organisation requires passwords to come from a password manager".into(),
            ));
        }
        self.source_allowed(&SecretRef::Vault(String::new()))
    }
    /// Whether passwords may be kept in the built-in vault now: what the host editor and the sign-in
    /// question offer.
    #[must_use]
    pub fn can_keep_secrets(&self) -> bool {
        self.settings.text("vault.save_passwords") != "never" && self.vault_allowed().is_ok()
    }
    /// Whether a password could be kept if only there were a vault: one can be made now.
    #[must_use]
    pub fn vault_to_make(&self) -> bool {
        self.can_keep_secrets() && self.secrets.vault_status() == VaultStatus::Missing
    }
    /// Whether the organisation lets the built-in vault keep passwords, whatever the person chose.
    #[must_use]
    pub fn vault_open(&self) -> bool {
        self.vault_allowed().is_ok()
    }
    /// Whether a host may name a password manager's reference: not when the organisation's list of required
    /// sources has none but the built-in vault.
    #[must_use]
    pub fn can_refer_secrets(&self) -> bool {
        let required = self.settings.list("vault.required_providers");
        required.is_empty() || required.iter().any(|p| p != "vault")
    }
    /// Refuse a secret from a source the organisation doesn't list for hosts (ADR 0006 P5). `Ask` always goes:
    /// nothing is kept.
    fn source_allowed(&self, r: &SecretRef) -> Result<()> {
        let required = self.settings.list("vault.required_providers");
        let Some(id) = crate::secrets::provider_of(r) else { return Ok(()) };
        if required.is_empty() || required.iter().any(|p| registry_id(p) == id) {
            return Ok(());
        }
        Err(Error::Denied(format!("your organisation requires hosts to use {}", required.join(", "))))
    }
    /// Refuse saving a host or group whose passwords come from a source the organisation doesn't list.
    pub(crate) fn options_allowed(&self, o: &crate::model::Options) -> Result<()> {
        let proxy = match &o.proxy {
            Some(
                crate::model::Proxy::Socks5 { password, .. } | crate::model::Proxy::Http { password, .. },
            ) => password.as_ref(),
            _ => None,
        };
        o.password.iter().chain(proxy).try_for_each(|r| self.source_allowed(r))
    }

    /// Keep a secret in the built-in vault and return where it is.
    pub async fn keep_secret(&self, name: &str, value: Secret) -> Result<SecretRef> {
        if self.settings.text("vault.save_passwords") == "never" {
            return Err(Error::Denied("saving passwords is turned off".into()));
        }
        self.vault_allowed()?;
        if self.vault_to_make() {
            return Err(Error::Denied(NO_VAULT.into()));
        }
        let r = SecretRef::Vault(format!("{name}-{}", new_id()));
        let (s, r2) = (self.secrets.clone(), r.clone());
        // Its name is noted first, so it can be cleared away when nothing uses it any more.
        let mut kept: Vec<String> = self.store.setting(KEPT_SECRETS)?.unwrap_or_default();
        kept.push(r.to_string());
        self.store.set_setting(KEPT_SECRETS, &kept)?;
        tokio::task::spawn_blocking(move || s.put(&r2, &value))
            .await
            .map_err(|_| Error::Store("the secret could not be saved".into()))??;
        Ok(r)
    }

    // ---- connecting ----

    /// Remember a quick-connect host for this run only.
    pub fn loose_host(&self, mut q: crate::cli::QuickConnect) -> Id {
        if q.host.id.is_empty() {
            q.host.id = new_id();
        }
        let id = q.host.id.clone();
        let mut l = lock(&self.loose);
        for h in q.hops {
            l.insert(h.id.clone(), h);
        }
        l.insert(id.clone(), q.host);
        lock(&self.loose_keys).extend(q.keys);
        id
    }

    /// Keep a session's host under a name: a new one is added, one already kept takes the name.
    pub fn keep_session(&self, session: &str, label: &str) -> Result<Id> {
        let live = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let id =
            live.host.clone().ok_or_else(|| Error::Invalid("this session has no host to save".into()))?;
        let mut h = self.host(&id).ok_or_else(|| Error::NotFound("that host".into()))?;
        let kept = self.store.get::<Host>(&id)?.is_some();
        h.label = label.trim().to_string();
        if !kept {
            if id.starts_with("wsl:") {
                h.id = String::new();
            }
            // The name typed while signing in is part of it; the password never is.
            if h.options.username.as_deref().unwrap_or_default().is_empty() {
                let user = lock(&live.ssh).as_ref().map(|c| c.target().user.clone());
                h.options.username = user.filter(|u| !u.is_empty());
            }
            if let Some(k) = &h.options.key
                && self.store.get::<Key>(k)?.is_none()
            {
                let key = lock(&self.loose_keys).iter().find(|x| x.id == *k).cloned();
                self.store.put_all(key.as_slice(), "")?;
            }
            for hop in h.options.jump.iter().flatten() {
                if self.store.get::<Host>(hop)?.is_none()
                    && let Some(mut x) = self.host(hop)
                {
                    x.extra.insert(crate::import::HIDDEN.into(), "true".into());
                    self.store.put(&x)?;
                }
            }
        }
        self.save_host(h)
    }

    /// Keep the name and password of a session with its host; a host that isn't kept yet is added. The
    /// password goes to the vault, never to our own files. `from` is what the connection started from
    /// ([`Core::basis`]): a host edited since to reach another server, or to sign in another way, keeps what the
    /// person gave it, and one removed since isn't made again.
    pub async fn keep_sign_in(
        &self,
        session: &str,
        from: &hosts::Basis,
        user: String,
        password: Secret,
    ) -> Result<()> {
        let live = self.session(session).ok_or_else(|| Error::NotFound("that session".into()))?;
        let mut id = live.host.clone().ok_or_else(|| Error::NotFound("that host".into()))?;
        // The name and password are for what it was then; a host that was only now added has nothing else.
        let mut sign_in = true;
        match self.store.get::<Host>(&id)? {
            Some(now) if !from.same_sign_in(&self.basis(&now)) => return Err(changed_while_connecting()),
            Some(_) => {}
            None if from.saved() => return Err(Error::NotFound("that host".into())),
            None => {
                // Not the terminal's title: the server sets that.
                let h = self.host(&id).ok_or_else(|| Error::NotFound("that host".into()))?;
                let label = if h.label.is_empty() { h.address } else { h.label };
                id = self.keep_session(session, &label)?;
                sign_in = false;
            }
        }
        let r = self.keep_secret("password", password).await?;
        let kept = self.keep_found(&id, from, sign_in, |h| {
            h.options.username = Some(user);
            h.options.password = Some(r);
        })?;
        if !kept {
            return Err(changed_while_connecting());
        }
        Ok(())
    }
    /// Forget every password typed in this run.
    pub fn forget_typed(&self) {
        for s in self.sessions() {
            *lock(&s.typed) = None;
        }
        for d in self.desktops() {
            *lock(&d.typed) = None;
        }
    }

    // ---- history ----

    /// Put a session that connected in the history.
    fn remember(&self, live: &Live, h: &Host) {
        let mut h = h.clone();
        let kept = matches!(self.store.get::<Host>(&h.id), Ok(Some(_)));
        let mut v = Visit { title: live.title(), at: self.now(), ..Visit::default() };
        if !kept && !h.id.starts_with("wsl:") {
            if h.options.username.as_deref().unwrap_or_default().is_empty() {
                let user = lock(&live.ssh).as_ref().map(|c| c.target().user.clone());
                h.options.username = user.filter(|u| !u.is_empty());
            }
            v.hops = h.options.jump.iter().flatten().filter_map(|id| self.host(id)).collect();
            v.keys = lock(&self.loose_keys)
                .iter()
                .filter(|k| h.options.key.as_ref() == Some(&k.id))
                .cloned()
                .collect();
            let o = &h.options;
            v.id = format!(
                "{}|{}|{}|{}",
                h.protocol.id(),
                o.username.as_deref().unwrap_or_default(),
                h.serial.as_ref().map_or(h.address.as_str(), |s| s.port.as_str()),
                o.port.unwrap_or_default()
            );
        } else {
            v.id.clone_from(&h.id);
        }
        h.options.password = None;
        v.host = Some(h);
        self.add_visit(v);
    }
    /// The same for a shell of this computer.
    pub fn remember_shell(&self, label: &str) {
        self.add_visit(Visit {
            id: format!("shell:{label}"),
            title: label.into(),
            at: self.now(),
            shell: label.into(),
            ..Visit::default()
        });
    }
    fn add_visit(&self, v: Visit) {
        if !self.settings.bool("history.enabled") || !self.settings.bool("logs.sessions_enabled") {
            return;
        }
        let _ = self.store.put(&v);
        let old: Vec<Id> = self.visits().into_iter().skip(MAX_VISITS).map(|v| v.id).collect();
        if !old.is_empty() {
            let _ = self.store.remove::<Visit>(&old, "");
        }
        self.tell(Event::Saved);
    }
    /// Sessions that were opened, the newest first.
    pub fn visits(&self) -> Vec<Visit> {
        let mut v = self.store.all::<Visit>().unwrap_or_default();
        v.sort_by_key(|v| std::cmp::Reverse(v.at));
        v
    }
    /// The host to open for one of them, made ready if it isn't kept.
    pub fn visit_host(&self, id: &str) -> Option<Id> {
        let v = self.store.get::<Visit>(id).ok().flatten()?;
        if let Some(protocol) = v.desktop {
            return self.host(id).filter(|h| h.protocol == protocol).map(|h| h.id);
        }
        let h = v.host?;
        if self.host(&h.id).is_some() {
            return Some(h.id);
        }
        let q = crate::cli::QuickConnect { host: h, hops: v.hops, keys: v.keys, ..Default::default() };
        Some(self.loose_host(q))
    }
    /// Take one out of the history, or everything.
    pub fn forget_visits(&self, id: Option<&str>) -> Result<()> {
        let ids: Vec<Id> =
            id.map_or_else(|| self.visits().into_iter().map(|v| v.id).collect(), |id| vec![id.to_string()]);
        self.store.remove::<Visit>(&ids, "")?;
        self.tell(Event::Saved);
        Ok(())
    }

    /// Forget every session that was opened and every command that was typed.
    pub fn clear_history(&self) -> Result<()> {
        self.store.clear_history()?;
        self.forget_visits(None)
    }

    async fn net_proxy(&self, p: &Proxy) -> Result<NetProxy> {
        Ok(match p.clone() {
            Proxy::Socks5 { host, port, user, password } => {
                let password = self.secret_opt(password.as_ref()).await?;
                NetProxy::Socks5 { host, port, user, password }
            }
            Proxy::Http { host, port, user, password } => {
                let password = self.secret_opt(password.as_ref()).await?;
                NetProxy::Http { host, port, user, password }
            }
            Proxy::Command { .. } if self.settings.text("ssh_config.local_commands") == "off" => {
                return Err(Error::Denied("your settings do not allow a proxy command to run".into()));
            }
            Proxy::Command { command } => NetProxy::Command { command },
        })
    }

    /// Whether X11 is forwarded for this host, as a connection decides it: what an organisation decided, else the
    /// host's own choice, else its folders', else the setting.
    pub fn x11_forwarding(&self, h: &Host) -> bool {
        self.decided(hosts::effective(h, &self.groups()).x11_forwarding, "ssh.x11_forwarding")
    }

    /// What to write down as the host's own choice when the form, which showed [`Self::x11_forwarding`] of
    /// `shown`, is saved with `chosen`: nothing new when it wasn't touched, so a folder or the setting can still
    /// decide.
    pub fn x11_forwarding_to_save(&self, shown: &Host, chosen: bool) -> Option<bool> {
        if chosen == self.x11_forwarding(shown) { shown.options.x11_forwarding } else { Some(chosen) }
    }

    /// Whether this host's X11 programs are untrusted, as a connection decides it: a host or an organisation that
    /// asks for it wins, otherwise what its folders and the setting say.
    pub fn x11_untrusted(&self, h: &Host) -> bool {
        self.untrusted_of(hosts::effective(h, &self.groups()).x11_untrusted)
    }
    fn untrusted_of(&self, effective: Option<bool>) -> bool {
        effective == Some(true) || self.decided(effective, "ssh.x11_untrusted")
    }

    /// What to write down as the host's own choice when the form, which showed [`Self::x11_untrusted`] of `shown`,
    /// is saved with `chosen`: nothing new when it wasn't touched, so a folder or the setting can still decide.
    /// What an organisation requires is never written down.
    pub fn x11_untrusted_to_save(&self, shown: &Host, chosen: bool) -> Option<bool> {
        let r = self.settings.get("ssh.x11_untrusted");
        if r.locked && r.as_bool() {
            return shown.options.x11_untrusted;
        }
        if chosen == self.x11_untrusted(shown) { shown.options.x11_untrusted } else { Some(chosen) }
    }

    /// What an organisation decided comes before what a host says, and that before the setting.
    pub fn decided(&self, host: Option<bool>, key: &str) -> bool {
        let r = self.settings.get(key);
        if r.locked { r.as_bool() } else { host.unwrap_or_else(|| r.as_bool()) }
    }
    /// The same for a setting that is a number.
    pub fn decided_number(&self, host: Option<u32>, key: &str) -> u32 {
        let r = self.settings.get(key);
        let own = host.filter(|_| !r.locked);
        own.unwrap_or_else(|| u32::try_from(r.as_int()).unwrap_or_default())
    }

    /// Everything needed to connect to a host: settings from its groups, sign-in, the way there.
    pub fn target<'a>(&'a self, h: &'a Host, depth: usize) -> BoxFuture<'a, Result<Target>> {
        Box::pin(async move {
            if depth > 8 {
                return Err(Error::Invalid("the jump hosts go in a circle".into()));
            }
            let o = hosts::effective(h, &self.groups());
            let mut user = o.username.clone().unwrap_or_default();
            let (mut password, mut key) = (o.password.clone(), o.key.clone());
            if let Some(i) = &o.identity
                && let Some(i) = self.store.get::<Identity>(i)?
            {
                if user.is_empty() {
                    user = i.username;
                }
                password = password.or(i.password);
                key = key.or(i.key);
            }
            let mut jump = Vec::new();
            for id in o.jump.iter().flatten() {
                let hop = self.host(id).ok_or_else(|| Error::NotFound("a host to go through".into()))?;
                let mut t = self.target(&hop, depth + 1).await?;
                jump.append(&mut std::mem::take(&mut t.jump));
                jump.push(t);
            }
            let s = &self.settings;
            let flag = |v: Option<bool>, key: &str| self.decided(v, key);
            let agent = s.text("ssh.agent") != "off" && o.agent_auth.unwrap_or(true);
            let alive = s.get("ssh.keepalive_secs");
            let everyone = u32::try_from(alive.as_int()).unwrap_or(60);
            let (keys, key_warnings) = match key {
                Some(id) => self.sign_in_keys(h, &id).await?,
                None => Default::default(),
            };
            Ok(Target {
                label: h.label.clone(),
                host: h.address.clone(),
                port: o.port.unwrap_or(h.protocol.default_port()),
                user,
                password: self.secret_opt(password.as_ref()).await?,
                keys,
                key_warnings,
                agent: if agent { Agent::System } else { Agent::Off },
                proxy: match &o.proxy {
                    Some(p) => Some(self.net_proxy(p).await?),
                    None => None,
                },
                jump,
                keepalive_secs: o.keepalive_secs.filter(|_| !alive.locked).unwrap_or(everyone),
                compression: flag(o.compression, "ssh.compression"),
                // An organisation may rule it out for all, never in for a host that was told not to.
                legacy: o.legacy_algorithms != Some(false)
                    && flag(o.legacy_algorithms, "ssh.allow_legacy_algorithms"),
                post_quantum: flag(o.post_quantum, "ssh.post_quantum"),
                agent_forwarding: flag(o.agent_forwarding, "ssh.agent_forwarding"),
                x11: flag(o.x11_forwarding, "ssh.x11_forwarding"),
                // A host that asks for it keeps it whatever else says: it only narrows what the server gets.
                x11_untrusted: self.untrusted_of(o.x11_untrusted),
                host_keys: match s.text("ssh.strict_host_keys").as_str() {
                    "strict" => HostKeyPolicy::Strict,
                    "accept_new" => HostKeyPolicy::AcceptNew,
                    _ => HostKeyPolicy::Ask,
                },
                allowed: crate::session::ssh::Allowed {
                    kex: Some(s.list("ssh.kex")),
                    ciphers: Some(s.list("ssh.ciphers")),
                    host_keys: Some(s.list("ssh.host_key_algorithms")),
                    macs: Some(s.list("ssh.macs")),
                },
            })
        })
    }

    /// A signed-in connection to a host: one that is open already, or a new one.
    /// Same host and user, same connection.
    pub async fn ssh(&self, host: &str) -> Result<Ssh> {
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let open = lock(&self.sessions)
            .iter()
            .filter(|s| s.host.as_deref() == Some(host))
            .find_map(|s| lock(&s.ssh).clone().filter(|c| !c.is_closed() && self.fits(c, &h)));
        match open {
            Some(c) => Ok(c),
            None => self.ssh_apart(host).await,
        }
    }
    /// A connection to the host that is open already, a terminal's or one shared in the background. Never makes one.
    pub fn ssh_ready(&self, host: &str) -> Option<Ssh> {
        let h = self.host(host)?;
        let good = |c: &Ssh| !c.is_closed() && self.fits(c, &h);
        let sessions = self.sessions();
        let live = sessions.iter().filter(|s| s.host.as_deref() == Some(host));
        let open = live.filter_map(|s| lock(&s.ssh).clone()).find(good);
        open.or_else(|| lock(&self.shared).get(host).filter(|c| good(c)).cloned())
    }
    /// A connection only the caller has, and closes. Not `attended`: nobody is there, so a server whose key isn't
    /// known or a sign-in that needs an answer fails instead of asking.
    pub async fn ssh_own(&self, host: &str, attended: bool) -> Result<Ssh> {
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let t = forward_target(self.target(&h, 0).await?);
        if attended {
            return self.connect_ssh(&t, "", CONNECT_TIMEOUT).await;
        }
        let env = Env { prompter: Arc::new(Nobody), ..self.env("") };
        tokio::time::timeout(CONNECT_TIMEOUT, ssh::connect(&t, &env))
            .await
            .map_err(|_| Error::Connect(format!("{} took too long", t.host)))?
    }
    /// The same, but never the connection a terminal is using.
    pub async fn ssh_apart(&self, host: &str) -> Result<Ssh> {
        let h = self.host(host).ok_or_else(|| Error::NotFound("that host".into()))?;
        let have = || lock(&self.shared).get(host).filter(|c| !c.is_closed() && self.fits(c, &h)).cloned();
        if let Some(c) = have() {
            return Ok(c);
        }
        let turn = lock(&self.making).entry(host.into()).or_default().clone();
        let _turn = turn.lock().await;
        if let Some(c) = have() {
            return Ok(c);
        }
        let t = forward_target(self.target(&h, 0).await?);
        let c = self.connect_ssh(&t, "", CONNECT_TIMEOUT).await?;
        lock(&self.shared).insert(host.into(), c.clone());
        Ok(c)
    }
    /// Whether a connection goes where the host says now, as the user it names.
    fn fits(&self, c: &Ssh, h: &Host) -> bool {
        let (t, o) = (c.target(), hosts::effective(h, &self.groups()));
        let mut user = o.username.clone().unwrap_or_default();
        if user.is_empty()
            && let Some(i) = o.identity.as_deref().and_then(|i| self.store.get::<Identity>(i).ok().flatten())
        {
            user = i.username;
        }
        let hops: Vec<String> = o
            .jump
            .iter()
            .flatten()
            .filter_map(|j| self.host(j))
            .map(|j| j.address.trim().to_string())
            .collect();
        t.host.trim() == h.address.trim()
            && t.port == o.port.unwrap_or(22)
            && (user.is_empty() || user == t.user)
            && (hops.is_empty() || hops.iter().eq(t.jump.iter().map(|j| &j.host)))
    }
    /// Connect, without waiting for ever for a silent server. Questions to the person take as long as they take.
    async fn connect_ssh(&self, t: &Target, session: &str, limit: Duration) -> Result<Ssh> {
        let env = self.env(session);
        self.in_time(ssh::connect(t, &env), session, &t.host, limit).await
    }
    /// Do something that mustn't take for ever, except while the person is being asked something.
    async fn in_time<T>(
        &self,
        work: impl Future<Output = Result<T>>,
        session: &str,
        host: &str,
        limit: Duration,
    ) -> Result<T> {
        tokio::pin!(work);
        loop {
            match tokio::time::timeout(limit, &mut work).await {
                Ok(r) => return r,
                Err(_) if lock(&self.waiting).iter().any(|(p, _)| p.session == session) => {}
                Err(_) => return Err(Error::Connect(format!("{host} took too long"))),
            }
        }
    }

    /// A plain stream to a host, through its jump hosts or proxy.
    pub(crate) async fn reach(&self, h: &Host, o: &crate::model::Options, port: u16) -> Result<AnyStream> {
        if o.jump.as_ref().is_some_and(|j| !j.is_empty()) {
            self.allowed(Protocol::Ssh)?;
            // Through all of them, in order.
            let mut hops = self.target(h, 0).await?.jump;
            let Some(mut last) = hops.pop() else {
                return Err(Error::NotFound("the host to go through".into()));
            };
            last.jump.extend(hops);
            let via = self.connect_ssh(&forward_target(last), "", CONNECT_TIMEOUT).await?;
            return Ok(Box::new(via.direct(&h.address, port).await?));
        }
        let proxy = match &o.proxy {
            Some(p) => Some(self.net_proxy(p).await?),
            None => None,
        };
        let user = o.username.clone().unwrap_or_default();
        crate::session::net::open(&*self.dialer, proxy.as_ref(), &h.address, port, &user).await
    }

    // ---- sessions ----

    pub fn sessions(&self) -> Vec<Arc<Live>> {
        lock(&self.sessions).clone()
    }
    pub fn session(&self, id: &str) -> Option<Arc<Live>> {
        lock(&self.sessions).iter().find(|s| s.id == id).cloned()
    }

    pub fn term_options(&self, o: &crate::model::Options) -> TermOptions {
        let s = &self.settings;
        let words = s.text("terminal.word_delimiters");
        TermOptions {
            scrollback: usize::try_from(s.int("terminal.scrollback_lines")).unwrap_or(100_000),
            word_delimiters: if words.is_empty() { TermOptions::default().word_delimiters } else { words },
            allow_clipboard: s.text("terminal.osc52_clipboard") != "off",
            cursor: match s.text("terminal.cursor_shape").as_str() {
                "underline" => Cursor::Underline,
                "bar" => Cursor::Bar,
                _ => Cursor::Block,
            },
            cursor_blink: s.bool("terminal.cursor_blink"),
            answerback: String::new(),
            lock_title: o.lock_title.unwrap_or(false),
        }
    }

    fn new_live(
        &self,
        title: &str,
        host: Option<&Host>,
        protocol: Protocol,
        size: (usize, usize),
    ) -> Arc<Live> {
        let o = host.map(|h| hosts::effective(h, &self.groups())).unwrap_or_default();
        let me = self.me.clone();
        let id = host.map(|h| h.id.clone());
        let host_id = id.clone();
        let tell: crate::live::Tell = Arc::new(move |id, n| {
            if let Some(c) = me.upgrade() {
                // A session is evidence of whether its host answers (ADR 0028).
                if let (Notice::State(s), Some(h)) = (&n, &host_id) {
                    c.session_seen(h, s);
                }
                // A command ended: Assist may remark on it (ADR 0032 §3).
                if let Notice::Term(crate::terminal::TermEvent::CommandDone(code)) = &n {
                    c.assist_command_done(id, *code);
                }
                c.tell(Event::Session(id.into(), n));
            }
        });
        let l = Live::new(&new_id(), title, id, protocol, size, self.term_options(&o), tell);
        l.read_only.store(o.read_only.unwrap_or(false), Ordering::Relaxed);
        l.count_in(&self.scrollback);
        lock(&self.sessions).push(l.clone());
        l
    }

    /// Take over the memory limit the settings, or the company, give all scrollback now.
    pub(crate) fn fit_scrollback(&self) {
        let limit = crate::scrollback::limit(&self.settings);
        if limit != self.scrollback.limit() {
            self.scrollback.set_limit(limit);
        }
    }

    /// Open a host in a new session. It starts connecting at once.
    pub fn open_host(&self, id: &str, size: (usize, usize)) -> Result<Arc<Live>> {
        use Protocol as P;
        let mut h = self.host(id).ok_or_else(|| Error::NotFound("that host".into()))?;
        self.allowed(h.protocol)?;
        if !matches!(h.protocol, P::Ssh | P::Mosh | P::Telnet | P::Rlogin | P::Serial | P::Shell | P::Wsl) {
            return Err(Error::Unsupported(format!("{} doesn't open in a terminal", h.protocol.id())));
        }
        h.last_used = self.now();
        // Only when it was used, on the host as it is saved: not this copy of it.
        self.note_used(id, h.last_used)?;
        let title = if h.label.is_empty() { h.address.clone() } else { h.label.clone() };
        let l = self.new_live(&title, Some(&h), h.protocol, size);
        self.run(l.clone(), Source::Host(h.id))?;
        Ok(l)
    }
    /// Open a program on this computer.
    pub fn open_shell(&self, choice: &str, folder: Option<&str>, size: (usize, usize)) -> Result<Arc<Live>> {
        let mut p = self
            .shells()
            .into_iter()
            .find(|p| choice.is_empty() || p.path == choice)
            .ok_or_else(|| Error::NotFound(choice.into()))?;
        if let Some(folder) = folder {
            p.folder =
                Some(crate::session::folder::existing(folder).ok_or_else(|| Error::NotFound(folder.into()))?);
        }
        let live = self.open_program(p, size)?;
        let _ = live.shell_choice.set(choice.into());
        Ok(live)
    }

    /// The reopenable part of a terminal. Arbitrary programs and transient connections have none.
    pub fn saved_terminal(&self, id: &str) -> Option<crate::workspace::SavedPane> {
        // A view of an AI program's commands is no terminal: there is nothing of it to open again.
        let live = self.session(id).filter(|l| !l.is_view())?;
        let host = live.host.as_deref().filter(|h| self.workspace_host(h).is_some()).map(str::to_owned);
        let shell = live.shell_choice.get().cloned();
        (host.is_some() || shell.is_some()).then(|| crate::workspace::SavedPane {
            id: live.id.clone(),
            host,
            shell,
            folder: live.saved_folder(),
            ..Default::default()
        })
    }

    /// Resolve a durable host reference. One-off CLI connections are outside the saved catalogue.
    pub fn workspace_host(&self, id: &str) -> Option<Host> {
        if crate::managed::is_managed(id) || id.starts_with("wsl:") {
            return self.host(id);
        }
        self.store.get::<Host>(id).ok().flatten()
    }

    /// Open a program on this computer.
    pub fn open_program(&self, p: Program, size: (usize, usize)) -> Result<Arc<Live>> {
        self.allowed(Protocol::Shell)?;
        let l = self.new_live(&p.label, None, Protocol::Shell, size);
        self.run(l.clone(), Source::Program(p))?;
        Ok(l)
    }
    /// Show a link that is already running (recordings, demos).
    pub fn open_link(&self, title: &str, link: Link, size: (usize, usize)) -> Arc<Live> {
        self.open_link_as(title, link, size, Protocol::Shell)
    }
    /// The same, shown as a terminal of this kind (a recorded SSH session, for one).
    pub fn open_link_as(
        &self,
        title: &str,
        link: Link,
        size: (usize, usize),
        protocol: Protocol,
    ) -> Arc<Live> {
        let l = self.new_live(title, None, protocol, size);
        let l2 = l.clone();
        self.runtime.spawn(async move {
            let (_, why) = l2.serve(link, &work::time_text).await;
            l2.set_state(State::Ended(why));
        });
        l
    }
    pub fn shells(&self) -> Vec<Program> {
        // In a Flatpak they are asked of the computer, which can take a moment: by a worker, asked as Shellglow
        // starts. Only the first answer is waited for; after that the list found last stands while a worker asks
        // again, and a change is told (ADR 0017, item 7).
        if shellglow_osbind::host::sandboxed() {
            return self.shells_from_the_computer();
        }
        let mut kept = lock(&self.shells_found);
        match kept.as_ref() {
            Some((at, found)) if at.elapsed() < Duration::from_secs(60) => found.clone(),
            _ => {
                let found = local::shells(&local::on_path);
                *kept = Some((std::time::Instant::now(), found.clone()));
                found
            }
        }
    }
    /// [`Core::shells`] in a Flatpak.
    fn shells_from_the_computer(&self) -> Vec<Program> {
        let kept = lock(&self.shells_found);
        let Some((at, found)) = kept.as_ref() else {
            // Never answered yet: the first answer is waited for, a few seconds at most.
            self.ask_for_shells();
            let (kept, _) = self
                .shells_answered
                .wait_timeout_while(kept, Duration::from_secs(12), |kept| kept.is_none())
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if kept.is_none() {
                self.shells_gave_up.store(true, Ordering::SeqCst);
            }
            return kept.as_ref().map(|(_, found)| found.clone()).unwrap_or_default();
        };
        let (old, found) = (at.elapsed() >= Duration::from_secs(60), found.clone());
        drop(kept);
        if old {
            self.ask_for_shells();
        }
        found
    }
    /// In a Flatpak, a worker asks the computer for its shells, unless one is asking already.
    fn ask_for_shells(&self) {
        if self.shells_asking.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            self.shells_asking.store(false, Ordering::SeqCst);
            return;
        };
        self.runtime.spawn(async move {
            let now =
                tokio::task::spawn_blocking(|| local::shells(&local::on_path)).await.unwrap_or_default();
            let changed = {
                let mut kept = lock(&me.shells_found);
                // None found is likely the computer not answering: what was found before stays, and the next call
                // asks again rather than in a minute.
                let at = if now.is_empty() {
                    std::time::Instant::now()
                        .checked_sub(Duration::from_secs(60))
                        .unwrap_or_else(std::time::Instant::now)
                } else {
                    std::time::Instant::now()
                };
                let before = kept.take().map(|(_, found)| found);
                let now = match before {
                    Some(ref found) if now.is_empty() => found.clone(),
                    _ => now,
                };
                let changed = before.is_some_and(|found| found != now);
                *kept = Some((at, now));
                changed
            };
            let changed = changed | me.shells_gave_up.swap(false, Ordering::SeqCst);
            me.shells_asking.store(false, Ordering::SeqCst);
            me.shells_answered.notify_all();
            // The lists that show them are read again.
            if changed {
                me.tell(Event::Saved);
            }
        });
    }
    pub fn close_session(&self, id: &str) {
        if let Some(s) = self.session(id) {
            // A view of what a program runs is not a session of the host's.
            let view = s.is_view();
            s.close();
            // "Ask once per session" yeses for its host end with it (ADR 0021 R2).
            if !view && let (Some(host), Some(gate)) = (s.host.as_deref(), self.gate.get()) {
                gate.session_closed(host);
            }
        }
        lock(&self.sessions).retain(|s| s.id != id);
        lock(&self.waiting).retain(|(p, _)| p.session != id);
        self.sign_in_ended(id, false);
        self.assist.forget(id);
    }
    /// Connect again, in the same tab.
    pub fn reconnect(&self, id: &str) -> Result<()> {
        let s = self.session(id).ok_or_else(|| Error::NotFound("that session".into()))?;
        // Asked twice in a row: one is enough. A view of an AI program's commands never connects.
        if !matches!(s.state(), State::Ended(_) | State::Retrying(_)) || s.is_view() {
            return Ok(());
        }
        let host =
            s.host.clone().ok_or_else(|| Error::Unsupported("this session can't be opened again".into()))?;
        self.run(s, Source::Host(host))
    }

    /// The program a saved local shell runs.
    fn local_program(&self, h: &Host, o: &crate::model::Options) -> Program {
        let found = self.shells().into_iter().find(|s| h.address.is_empty() || s.answers_to(&h.address));
        let other = Program { label: h.label.clone(), path: h.address.clone(), ..Program::default() };
        let mut p = found.unwrap_or(other);
        p.folder = o.local_folder.clone().filter(|f| !f.is_empty());
        p.env = o.env.clone().unwrap_or_default().into_iter().collect();
        p
    }
    /// The folder of this computer a source starts in, if it works with this computer's files.
    fn starts_in(&self, source: &Source) -> Option<String> {
        let found;
        let p = match source {
            Source::Program(p) => p,
            Source::Host(id) => {
                let h = self.host(id).filter(|h| h.protocol == Protocol::Shell)?;
                found = self.local_program(&h, &hosts::effective(&h, &self.groups()));
                &found
            }
        };
        p.starts_in()
    }

    fn run(&self, live: Arc<Live>, source: Source) -> Result<()> {
        let core = self.arc()?;
        *lock(&live.place) = self.starts_in(&source).map(Place::starting_in);
        live.forget_folder();
        self.start_log(&live);
        live.set_state(State::Connecting(String::new()));
        let turn = live.runs.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        self.runtime.spawn(async move {
            let mut attempt = 0u32;
            let mut worked = false;
            loop {
                live.set_state(State::Connecting(String::new()));
                let started = Instant::now();
                // A clean end (a code) is final; a lost connection (no code) may come back.
                let connected = tokio::select! {
                    r = core.connect(&live, &source, worked) => r,
                    // The tab was closed meanwhile.
                    () = live.until_closed() => return,
                };
                core.sign_in_ended(&live.id, connected.is_ok());
                let (code, why) = match connected {
                    Ok(link) => {
                        worked = true;
                        core.after_connect(&live, &source);
                        live.serve(link, &work::time_text).await
                    }
                    Err(Error::Connect(m)) if worked => (None, m),
                    Err(e) => (Some(-1), e.to_string()),
                };
                *lock(&live.ssh) = None;
                if let Some(place) = lock(&live.place).as_mut() {
                    place.ended();
                }
                live.flush_recording();
                let again = code.is_none() && worked && core.wants_reconnect(&live);
                if live.is_closed() || !again || matches!(source, Source::Program(_)) {
                    live.set_state(State::Ended(why));
                    return;
                }
                if started.elapsed() > Duration::from_secs(60) {
                    attempt = 0;
                }
                let max = u64::try_from(core.settings.int("ssh.reconnect_max_delay_secs")).unwrap_or(30);
                let wait = backoff(attempt, max);
                attempt += 1;
                live.set_state(State::Retrying(wait));
                for _ in 0..wait * 10 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    // Closed, or connected again by hand.
                    if live.is_closed() || live.runs.load(std::sync::atomic::Ordering::Acquire) != turn {
                        return;
                    }
                }
            }
        });
        Ok(())
    }

    fn wants_reconnect(&self, live: &Live) -> bool {
        let h = live.host.as_deref().and_then(|h| self.host(h));
        let o = h.map(|h| hosts::effective(&h, &self.groups())).unwrap_or_default();
        self.decided(o.reconnect, "ssh.auto_reconnect")
    }

    /// Start a program of this computer in this tab. A shell is asked to say its folder when what shows its files
    /// is to follow it (ADR 0065); `follow` is what its host says about that.
    fn start_here(
        &self,
        live: &Live,
        p: &Program,
        follow: Option<bool>,
        (cols, rows): (u16, u16),
    ) -> Result<Link> {
        let code = ai::random_hex(16).filter(|_| self.decided(follow, "sftp.follow_terminal"));
        let asked = code.as_ref().and_then(|code| folder::asked(p, code));
        let (link, process, foreground) = local::start(asked.as_ref().unwrap_or(p), cols, rows)?;
        if let Some(place) = lock(&live.place).as_mut() {
            place.runs(p, process, code.filter(|_| asked.is_some()));
        }
        *lock(&live.foreground) = foreground;
        Ok(link)
    }

    async fn connect(&self, live: &Live, source: &Source, again: bool) -> Result<Link> {
        let size = live.with(|t| t.size());
        let (cols, rows) = (size.cols as u16, size.rows as u16);
        let h = match source {
            Source::Program(p) => return self.start_here(live, p, None, (cols, rows)),
            Source::Host(id) => self.host(id).ok_or_else(|| Error::NotFound("that host".into()))?,
        };
        let o = hosts::effective(&h, &self.groups());
        let term = o.term.clone().unwrap_or_else(|| "xterm-256color".into());
        let port = o.port.unwrap_or(h.protocol.default_port());
        let user = o.username.clone().unwrap_or_default();
        match h.protocol {
            Protocol::Ssh => {
                let mut t = self.target(&h, 0).await?;
                if let Some((user, password)) = lock(&live.typed).clone()
                    && (t.user.is_empty() || t.user == user)
                    && t.password.is_none()
                {
                    t.user = user;
                    t.password = Some(password);
                }
                let dialing = if again { RECONNECT_TIMEOUT } else { CONNECT_TIMEOUT };
                let c = self.connect_ssh(&t, &live.id, dialing).await?;
                if let Some((user, password, save)) = c.typed() {
                    *lock(&live.typed) = Some((user.clone(), password.clone()));
                    if save && let Ok(core) = self.arc() {
                        let (id, title) = (live.id.clone(), live.title());
                        // What it connected with: the host may be edited before this is kept.
                        let from = self.basis(&h);
                        *lock(&live.ssh) = Some(c.clone());
                        self.runtime.spawn(async move {
                            match core.keep_sign_in(&id, &from, user, password).await {
                                Ok(()) => core.tell(Event::Toast(Toast::Done(title))),
                                Err(e) => core.tell(Event::Toast(Toast::Error(crate::words::plain(&e)))),
                            }
                        });
                    }
                }
                let req = ShellRequest {
                    term,
                    cols,
                    rows,
                    env: o.env.clone().unwrap_or_default().into_iter().collect(),
                    command: o.command.clone().filter(|c| !c.trim().is_empty()),
                };
                let link = c.shell(&req).await?;
                *lock(&live.ssh) = Some(c);
                Ok(link)
            }
            Protocol::Telnet | Protocol::Rlogin => {
                let work = async {
                    let stream = self.reach(&h, &o, port).await?;
                    if h.protocol == Protocol::Telnet {
                        return Ok(plain::telnet(stream, &term, cols, rows));
                    }
                    plain::rlogin(stream, &user, &user, &term, cols, rows).await
                };
                self.in_time(work, &live.id, &h.address, CONNECT_TIMEOUT).await
            }
            Protocol::Serial => serial::open(&h.serial.clone().unwrap_or_default()),
            Protocol::Mosh => local::open(&local::mosh(&user, &h.address, port)?, cols, rows),
            Protocol::Wsl => local::open(&local::wsl(&h.address, &user), cols, rows),
            Protocol::Shell => {
                self.start_here(live, &self.local_program(&h, &o), o.follow_folder, (cols, rows))
            }
            p => Err(Error::Unsupported(format!("{} doesn't open in a terminal", p.id()))),
        }
    }

    /// The host's "Run when connected": its snippet, filled in as one run by hand, then its macro. It runs for
    /// every new connection, as always; what can't run is said once, for the session's `first` connection.
    async fn run_at_start(&self, live: &Arc<Live>, o: &Options, first: bool) {
        let tell = |why: NotRun| {
            if first {
                self.tell(Event::NotRun(live.id.clone(), why));
            }
        };
        if let Some(id) = o.startup_snippet.as_deref() {
            match self.store.get::<Snippet>(id) {
                Ok(Some(s)) => {
                    if let Err(why) = self.start_snippet(&live.id, &s) {
                        tell(why);
                    }
                }
                _ => tell(NotRun::SnippetGone),
            }
        }
        if let Some(id) = o.startup_macro.as_deref() {
            let name = self.store.get::<Macro>(id).ok().flatten().map(|m| m.label);
            match name {
                None => tell(NotRun::MacroGone),
                Some(name) if !self.settings.bool("macros.enabled") => tell(NotRun::MacrosOff(name)),
                Some(name) => match self.play_macro_as(id, &live.id, true).await {
                    Ok(_) | Err(Error::Cancelled) => {}
                    Err(e) => tell(NotRun::Refused { name, why: crate::words::plain(&e) }),
                },
            }
        }
    }

    /// Types a snippet into a session that just connected. Nobody may be there to answer it: what it asks for
    /// takes the suggested answer written in the snippet, and without one nothing is typed.
    fn start_snippet(&self, session: &str, s: &Snippet) -> std::result::Result<(), NotRun> {
        let name = || s.label.clone();
        if !self.settings.bool("snippets.enabled") {
            return Err(NotRun::SnippetsOff(name()));
        }
        let variables = crate::snippets::unanswered(&s.script);
        if !variables.is_empty() {
            return Err(NotRun::Asks { snippet: name(), variables });
        }
        match self.type_snippet_as(session, &s.script, &BTreeMap::new(), true) {
            // Closed already: nothing to say about it.
            Ok(()) | Err(Error::NotFound(_)) => Ok(()),
            Err(e) => Err(NotRun::Refused { name: name(), why: crate::words::plain(&e) }),
        }
    }

    fn after_connect(&self, live: &Arc<Live>, source: &Source) {
        let Source::Host(id) = source else { return };
        let Some(h) = self.host(id) else { return };
        self.remember(live, &h);
        let o = hosts::effective(&h, &self.groups());
        let Ok(core) = self.arc() else { return };
        // Said before the terminal is ready: an AI program that holds it types only once this is done.
        let setting_up = (o.startup_snippet.is_some() || o.startup_macro.is_some()).then(|| live.set_up());
        let l = live.clone();
        let link = live.links.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        self.runtime.spawn(async move {
            // Let the prompt appear first.
            tokio::time::sleep(Duration::from_millis(350)).await;
            // Dropped and connected again meanwhile: that connection's own turn types it, once.
            if l.links.load(std::sync::atomic::Ordering::Acquire) == link {
                core.run_at_start(&l, &o, link == 1).await;
            }
            drop(setting_up);
            let conn = lock(&l.ssh).clone();
            // The system's name, for the host's icon.
            if h.os.is_empty()
                && let Some(c) = conn
                && let Ok(out) = c.exec(hosts::OS_PROBE, None, 8192, Duration::from_secs(8)).await
            {
                // Windows' shells answer the probe on their error output.
                let os = hosts::detect_os_output(
                    &String::from_utf8_lossy(&out.stdout),
                    &String::from_utf8_lossy(&out.stderr),
                );
                // In one step: the host may be saved with other changes at this very moment.
                if core.store.edit::<Host>(&h.id, "", |h| h.os = os).is_ok() {
                    core.tell(Event::Saved);
                }
            }
            if core.decided(o.monitoring, "ssh.monitoring") {
                core.start_monitor(&l.id);
            }
        });
    }

    // ---- password managers ----

    /// Whether a password manager (`onepassword`, `protonpass`, `passbolt`, `bitwarden`, `keepassxc`) is set up.
    pub fn manager_on(&self, id: &str) -> bool {
        self.settings.list("vault.providers").iter().any(|p| p == id)
    }
    /// Nothing about password managers changes while the app is locked.
    fn unlocked(&self) -> Result<()> {
        if self.secrets.is_locked() {
            return Err(Error::Denied("Shellglow is locked".into()));
        }
        Ok(())
    }
    /// Whether a password manager may be turned on here: company policy can fix the list.
    fn manager_allowed(&self, id: &str) -> Result<()> {
        self.unlocked()?;
        if self.settings.get("vault.providers").locked && !self.manager_on(id) {
            return Err(Error::Denied("your organisation doesn't allow this source of secrets".into()));
        }
        Ok(())
    }
    /// Where the Passbolt server is, as last given.
    pub fn passbolt_address(&self) -> String {
        self.settings.text(PASSBOLT_ADDRESS)
    }
    /// Connect Passbolt: try the account against the server, and keep it when it is accepted (the key and
    /// its passphrase in the built-in vault with the address they go to, which the settings show too).
    /// `Ready` means connected;
    /// anything else says why not, and nothing was kept. Blocks while the server is asked.
    pub fn passbolt_connect(
        &self,
        account: &PassboltAccount,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ProviderStatus> {
        self.manager_allowed("passbolt")?;
        let address = crate::secrets::https_address(&account.address)?;
        let fixed = self.settings.get(PASSBOLT_ADDRESS);
        // Compared as addresses: the organisation's may end in a slash.
        let set = crate::secrets::https_address(&self.passbolt_address()).ok();
        if fixed.locked && set.as_deref() != Some(address.as_str()) {
            return Err(Error::Denied("your organisation sets the Passbolt address".into()));
        }
        let _one = lock(&self.connecting);
        // Locked while waiting: nothing about password managers changes now.
        self.unlocked()?;
        // Kept with the account, or neither is: the account connected before then stays as it was.
        let commit = || {
            if !fixed.locked {
                let before = self.passbolt_address();
                self.settings.set(PASSBOLT_ADDRESS, shellglow_policy::Value::Str(address.clone()))?;
                if let Err(e) = self.set_manager_on("passbolt", true) {
                    let _ = self.settings.set(PASSBOLT_ADDRESS, shellglow_policy::Value::Str(before));
                    return Err(e);
                }
            } else {
                self.set_manager_on("passbolt", true)?;
            }
            // What the account before gave is not this one's.
            self.secrets.forget_from("passbolt");
            Ok(())
        };
        // Locking the app meanwhile takes it back too.
        let stop = || cancelled() || self.secrets.is_locked();
        self.passbolt.connect_then(account, &stop, &commit)
    }
    /// Forget what was kept to sign in to a password manager, leaving it set up or not as it was.
    pub fn forget_manager(&self, id: &str) -> Result<()> {
        self.unlocked()?;
        // After a connect on its way, which would otherwise keep half an account, or turn it on again.
        let _one = lock(&self.connecting);
        // Locked while waiting: nothing about password managers changes now.
        self.unlocked()?;
        self.forget_now(id)
    }
    fn forget_now(&self, id: &str) -> Result<()> {
        let done = match id {
            "passbolt" => self.passbolt.forget(),
            "bitwarden" => self.bitwarden.forget(),
            "keepassxc" => self.keepassxc.forget(),
            _ => return Ok(()),
        };
        // What it gave is no longer usable either, even when `vault.provider_cache_seconds` keeps values.
        self.secrets.forget_from(id);
        done
    }
    /// Connect Bitwarden: point its program at `server`, sign in with the account's API key and open the
    /// vault with the master password; all three are kept in the built-in vault when it worked. `Ready`
    /// means connected; anything else says why not, and nothing was kept. Blocks while its program runs.
    pub fn bitwarden_connect(
        &self,
        server: &str,
        account: &BitwardenAccount,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ProviderStatus> {
        self.manager_allowed("bitwarden")?;
        let _one = lock(&self.connecting);
        // Locked while waiting: nothing about password managers changes now.
        self.unlocked()?;
        // Locking the app meanwhile takes it back too.
        let stop = || cancelled() || self.secrets.is_locked();
        let status = self.bitwarden.connect(server, account, &stop);
        // What the account before gave is not this one's; and a connect that didn't finish forgot that account.
        self.secrets.forget_from("bitwarden");
        let status = status?;
        if status == ProviderStatus::Ready
            && let Err(e) = self.set_manager_on("bitwarden", true)
        {
            let _ = self.bitwarden.forget();
            return Err(e);
        }
        Ok(status)
    }
    /// Connect KeePassXC: ask the KeePassXC that is open to associate Shellglow with its database. KeePassXC
    /// shows its own dialog, where the person allows it; this waits for that. The association is kept in the
    /// built-in vault when it was allowed. `Ready` means connected; anything else says why not, and the
    /// association kept before stays. Blocks (ADR 0031).
    pub fn keepassxc_connect(&self, cancelled: &dyn Fn() -> bool) -> Result<ProviderStatus> {
        self.manager_allowed("keepassxc")?;
        let _one = lock(&self.connecting);
        // Locked while waiting: nothing about password managers changes now.
        self.unlocked()?;
        // Locking the app meanwhile takes it back too.
        let stop = || cancelled() || self.secrets.is_locked();
        let status = self.keepassxc.connect(&stop)?;
        if status == ProviderStatus::Ready {
            // What the association before gave is not this one's.
            self.secrets.forget_from("keepassxc");
            if let Err(e) = self.set_manager_on("keepassxc", true) {
                let _ = self.keepassxc.forget();
                return Err(e);
            }
        }
        Ok(status)
    }
    /// Bitwarden's items whose name holds some text, for picking one. Names only. Blocks.
    pub fn bitwarden_search(&self, words: &str) -> Result<Vec<crate::secrets::SecretName>> {
        if !self.manager_on("bitwarden") {
            return Err(Error::Unsupported("Bitwarden isn't set up".into()));
        }
        self.unlocked()?;
        self.bitwarden.search(words)
    }
    /// Set a password manager up, or take it away. The built-in vault always stays. Taking one away also
    /// forgets what was kept to sign in to it. Waits for a connect on its way.
    pub fn set_manager(&self, id: &str, on: bool) -> Result<()> {
        self.unlocked()?;
        let _one = lock(&self.connecting);
        // Locked while waiting: asked for before, so still made; forgetting the account waits until the app
        // is open again (`forget_left_over`).
        if self.secrets.is_locked() {
            self.set_manager_on(id, on)?;
            // Opened again meanwhile, after it looked for accounts left over: forgotten now instead.
            if !on && !self.secrets.is_locked() {
                return self.forget_now(id);
            }
            return Ok(());
        }
        self.set_manager_held(id, on)
    }
    /// Whether the organisation sets the Passbolt address.
    /// Where the Bitwarden account kept was connected, for its dialog to open there. Reads the vault: not
    /// for the window's thread.
    pub fn bitwarden_server(&self) -> Option<String> {
        self.unlocked().ok()?;
        self.bitwarden.server()
    }
    pub fn passbolt_address_fixed(&self) -> bool {
        self.settings.get(PASSBOLT_ADDRESS).locked
    }
    /// Turn a password manager on or off at once, for the window's thread: `None` with nothing done when a
    /// connect is on its way, whose sign-in may take a while to give up (`set_manager` waits for it). Turned
    /// off, what it gave is dropped at once, and what it kept to sign in is for [`Self::forget_if_off`]:
    /// forgetting may mean asking its program.
    pub fn set_manager_now(&self, id: &str, on: bool) -> Option<Result<()>> {
        let _one = match self.connecting.try_lock() {
            Ok(one) => one,
            Err(std::sync::TryLockError::Poisoned(one)) => one.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        let done = self.unlocked().and_then(|()| self.set_manager_on(id, on));
        if done.is_ok() && !on {
            self.secrets.forget_from(id);
        }
        Some(done)
    }
    /// Forget what was kept to sign in to a password manager turned off, unless it was turned on again (or
    /// connected) by then. Waits for a connect on its way.
    pub fn forget_if_off(&self, id: &str) -> Result<()> {
        self.unlocked()?;
        let _one = lock(&self.connecting);
        // Locked while waiting: nothing about password managers changes now.
        self.unlocked()?;
        if self.manager_on(id) { Ok(()) } else { self.forget_now(id) }
    }
    /// A manager turned off whose account wasn't forgotten then (the app locked first, say) has it forgotten
    /// once the app is open again: off this thread, so opening doesn't wait on its program.
    pub(super) fn forget_left_over(&self) {
        let left: Vec<&'static str> = [
            ("passbolt", self.passbolt.kept()),
            ("bitwarden", self.bitwarden.kept()),
            ("keepassxc", self.keepassxc.kept()),
        ]
        .into_iter()
        .filter(|(id, kept)| *kept && !self.manager_on(id))
        .map(|(id, _)| id)
        .collect();
        if left.is_empty() {
            return;
        }
        let Ok(core) = self.arc() else { return };
        self.runtime.spawn_blocking(move || {
            for id in left {
                let _ = core.forget_if_off(id);
            }
        });
    }
    fn set_manager_held(&self, id: &str, on: bool) -> Result<()> {
        self.set_manager_on(id, on)?;
        if on { Ok(()) } else { self.forget_now(id) }
    }
    fn set_manager_on(&self, id: &str, on: bool) -> Result<()> {
        // Already so, perhaps because the organisation set it: nothing to write.
        if self.manager_on(id) == on {
            return Ok(());
        }
        let mut v = self.settings.list("vault.providers");
        v.retain(|p| p != id);
        if on {
            v.push(id.into());
        }
        if !v.iter().any(|p| p == "vault") {
            v.insert(0, "vault".into());
        }
        self.settings.set("vault.providers", shellglow_policy::Value::List(v))?;
        self.secrets.choose(provider_ids(&self.settings));
        Ok(())
    }

    // ---- this computer ----

    /// The Linux systems installed under WSL, found without starting any of them.
    pub fn wsl_hosts(&self) -> Vec<Host> {
        if self.allowed(Protocol::Wsl).is_err() {
            return Vec::new();
        }
        let mut v = crate::import::import_wsl(local::wsl_names().join("\n").as_bytes()).hosts;
        for h in &mut v {
            // The same id every time, so a tab or a workspace can find it again.
            h.id = format!("wsl:{}", h.address);
        }
        v
    }

    // ---- locking and closing ----

    /// Call now and then: locks the vault when nobody has used it for a while.
    pub fn tick(&self) {
        // Logs grow while sessions run. Looking at every one of them is slow, so not at every tick.
        let due = {
            let mut at = lock(&self.logs_checked);
            let due = at.is_none_or(|t| t.elapsed() >= LOG_CHECKS);
            if due {
                *at = Some(Instant::now());
            }
            due
        };
        if due {
            self.make_room_for_logs();
        }
        self.updates_due();
        self.ai_tick();
        self.fit_scrollback();
        let refresh = lock(&self.managed_due).is_some_and(|at| Instant::now() >= at);
        if refresh {
            self.fetch_managed();
        }
        let locked = self.secrets.tick();
        // Told once, when it locks; whoever locked it, the lock already wiped what was typed.
        let before = self.was_locked.swap(locked, Ordering::AcqRel);
        self.edit_manager.set_locked(locked);
        if locked && !before {
            self.locked_now();
            self.desktops_locked();
            self.tell(Event::Locked);
        }
        // Whether saved hosts answer: never while locked (ADR 0028).
        self.check_hosts();
        // Whether the local ones open: looked for again now and then (only while there are any, never locked).
        self.look_for_local();
    }
    /// Close everything, for the end of the program.
    pub async fn shut_down(&self) {
        self.save_stops();
        // First, while the connections they use are still there.
        self.edit_manager.stop().await;
        self.transfers.stop().await;
        for s in self.sessions() {
            s.close();
        }
        for d in self.desktops() {
            d.close();
        }
        for r in self.forwards.lock().await.drain(..) {
            r.stop().await;
        }
        lock(&self.shared).clear();
    }
}

/// A provider's name in settings, as the registry names it.
fn registry_id(setting: &str) -> &str {
    match setting {
        "onepassword" => "1password",
        "protonpass" => "proton_pass",
        other => other,
    }
}

/// The secret providers that are set up, as the registry names them.
fn provider_ids(settings: &Settings) -> BTreeSet<String> {
    settings.list("vault.providers").iter().map(|n| registry_id(n).to_string()).collect()
}

/// A connection nothing but tunnels, files and commands use: no shell, agent or X11.
pub fn forward_target(mut t: Target) -> Target {
    t.agent_forwarding = false;
    t.x11 = false;
    t
}

enum Source {
    Host(Id),
    Program(Program),
}

/// A question goes away with whoever asked it.
struct Forget(Weak<Core>, u64);
impl Drop for Forget {
    fn drop(&mut self) {
        let Some(core) = self.0.upgrade() else { return };
        let before = lock(&core.waiting).len();
        lock(&core.waiting).retain(|(p, _)| p.id != self.1);
        if lock(&core.waiting).len() != before {
            core.tell(Event::Ask(self.1));
        }
    }
}

/// Answers every question with "cancel": nobody is there.
struct Nobody;
impl Prompter for Nobody {
    fn ask(&self, _: Question) -> BoxFuture<'_, Answer> {
        Box::pin(async { Answer::Cancel })
    }
    fn log(&self, _: String) {}
}

struct Asker {
    core: Weak<Core>,
    session: Id,
}
impl Prompter for Asker {
    fn ask(&self, question: Question) -> BoxFuture<'_, Answer> {
        Box::pin(async move {
            let Some(core) = self.core.upgrade() else { return Answer::Cancel };
            let (tx, rx) = oneshot::channel();
            let id = core.next.fetch_add(1, Ordering::Relaxed);
            let host = core.question_host(&self.session);
            let sign_in = matches!(question, Question::SignIn { .. }).then(|| question.clone());
            // Asked to sign in again: the login that answered last time didn't work, so it isn't linked.
            if sign_in.is_some() {
                core.sign_in_ended(&self.session, false);
            }
            let session = self.session.clone();
            lock(&core.waiting)
                .push((Pending { id, session, question, host, logins: Vec::new(), locked: Vec::new() }, tx));
            core.tell(Event::Ask(id));
            // A sign-in is offered the logins password managers keep for its host, once they are found.
            if let Some(asked) = sign_in {
                let finder = self.core.clone();
                core.runtime.spawn(async move {
                    if let Some(core) = finder.upgrade() {
                        core.offer_logins(id, &asked).await;
                    }
                });
            }
            drop(core);
            let _gone = Forget(self.core.clone(), id);
            rx.await.unwrap_or(Answer::Cancel)
        })
    }
    fn log(&self, line: String) {
        if let Some(core) = self.core.upgrade() {
            core.tell(Event::Log(self.session.clone(), line));
        }
    }
    fn x11_program_refused(&self, why: crate::session::x11::NoUntrusted) {
        if let Some(core) = self.core.upgrade() {
            core.tell(Event::X11ProgramRefused(self.session.clone(), why));
        }
    }
    fn x11_refused(&self, why: crate::session::x11::NoUntrusted) {
        if let Some(core) = self.core.upgrade() {
            core.tell(Event::X11Refused(self.session.clone(), why));
        }
    }
    fn x11_server_refused(&self) {
        if let Some(core) = self.core.upgrade() {
            core.tell(Event::X11ServerRefused(self.session.clone()));
        }
    }
}

fn expand_home(p: &str) -> PathBuf {
    match (p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")), dirs::home_dir()) {
        (Some(rest), Some(h)) => h.join(rest),
        _ => PathBuf::from(p),
    }
}

/// Cached host and group inventory, invalidated whenever the store or managed directory changes.
#[derive(Clone)]
pub(crate) struct InventoryCache {
    pub rev: (u64, i64, u64),
    pub hosts: Arc<Vec<Host>>,
    pub groups: Arc<Vec<Group>>,
    pub has_shell: bool,
    pub has_wsl: bool,
    pub local_programs: Arc<std::collections::HashSet<String>>,
}

impl Core {
    pub(crate) fn inventory_snapshot(&self) -> InventoryCache {
        let (store_gen, data_ver) = self.store.items_revision();
        let managed_gen = self.managed_gen.load(Ordering::Acquire);
        let rev = (store_gen, data_ver, managed_gen);
        if let Some(cached) = lock(&self.inventory).as_ref()
            && cached.rev == rev
        {
            return cached.clone();
        }
        let managed = self.managed();
        let mut hosts: Vec<Host> = self.store.all().unwrap_or_default();
        hosts.extend(managed.hosts.iter().cloned());
        let mut groups: Vec<Group> = self.store.all().unwrap_or_default();
        // The organisation's group shows only when it lists something.
        if !managed.hosts.is_empty() || managed.groups.len() > 1 {
            groups.extend(managed.groups.iter().cloned());
        }
        let has_shell = hosts.iter().any(|h| h.protocol == Protocol::Shell);
        let has_wsl = hosts.iter().any(|h| h.protocol == Protocol::Wsl);
        let local_programs = Arc::new(if has_shell {
            crate::online::local_programs(&hosts)
        } else {
            std::collections::HashSet::new()
        });
        let snap = InventoryCache {
            rev,
            hosts: Arc::new(hosts),
            groups: Arc::new(groups),
            has_shell,
            has_wsl,
            local_programs,
        };
        *lock(&self.inventory) = Some(snap.clone());
        snap
    }
    /// The person's hosts, then the organisation's (ADR 0004 M4).
    pub fn hosts(&self) -> Vec<Host> {
        self.inventory_snapshot().hosts.as_ref().clone()
    }
    pub fn groups(&self) -> Vec<Group> {
        self.inventory_snapshot().groups.as_ref().clone()
    }
    pub fn host(&self, id: &str) -> Option<Host> {
        if crate::managed::is_managed(id) {
            return self.managed().hosts.iter().find(|h| h.id == id).cloned();
        }
        self.store.get::<Host>(id).ok().flatten().or_else(|| lock(&self.loose).get(id).cloned()).or_else(
            || id.starts_with("wsl:").then(|| self.wsl_hosts().into_iter().find(|h| h.id == id)).flatten(),
        )
    }
}
