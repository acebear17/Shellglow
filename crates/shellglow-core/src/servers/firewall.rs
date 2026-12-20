// SPDX-License-Identifier: GPL-3.0-only
//! The firewall's way in for each server other computers may reach, open only while that server runs (ADR 0024).
//!
//! When a server starts listening for other computers, its port and protocol (no other) are let in for this program;
//! when it stops, when other computers may no longer connect, and when Shellglow quits, they are closed again. Each
//! change asks the system for an administrator's yes: Windows' own question (UAC), or polkit's on Linux (pkexec).
//! What Shellglow opened is written down (the ledger), so what a crash left open is closed at the next start.
//!
//! - **Windows Firewall:** one rule per port, for this program, on Private and work (Domain) networks, in the group
//!   [`GROUP`], named from fixed words and numbers alone. Done with Windows' own PowerShell commands, which name things
//!   the same in every language; the program's path never becomes part of a script's text.
//! - **firewalld:** the port in the default zone, at run time only (no `--permanent`): a restart never leaves it open.
//! - **ufw:** one rule per port and protocol with Shellglow's comment, deleted again as exactly that rule.
//! - **nftables** (its own `table inet filter` whose input drops by default): a chain of Shellglow's own, jumped to
//!   from that input chain, at run time only.
//! - Without a firewall nothing is needed; a firewall Shellglow can't change safely is only named, never touched.
//!
//! Every command is a program with its arguments in a list, never a shell's text built from anything; the shell
//! scripts (one finds Shellglow's nftables jumps by listing them; two read ufw's list and add or delete its rules, so
//! each change asks once) are fixed text with the tool, ports and protocols as arguments. Everything that runs goes
//! through a [`Runner`], so tests never touch this computer's firewall.
//!
//! # Who owns what is open
//!
//! One model decides when a rule is made and when it goes; nothing else closes anything.
//!
//! 1. **A rule is a port.** What the [`Keeper`] counts is the thing in the firewall: a protocol and its ports,
//!    whatever server it was made for (two servers on one port share it), and on Windows the Public networks' rule,
//!    which is there while any port rule is.
//! 2. **A start owns a lease.** Each start that asks ([`Keeper::open`]) gets a [`Lease`] on the rules it needs,
//!    whether they were made for it or were there already. A rule goes only when its last lease is given back
//!    ([`Keeper::release`]), and a lease is given back only by whoever has it, once its server no longer listens:
//!    a start that failed gives back its own and nothing else; turning other computers away closes nothing under a
//!    server that still listens. A rule that was there before Shellglow asked is never taken away.
//! 3. **A start belongs to a stretch of time.** The [`Epoch`] is taken when the start is asked for. Turning other
//!    computers away ([`Keeper::turn_away`]) or quitting ([`Keeper::quit`]) ends it: from then on that start gets
//!    no lease, and a lease it has is no longer honoured ([`Keeper::honours`]), also when other computers are let
//!    connect again meanwhile. At quitting everything is closed, whoever has a lease on it
//!    ([`Keeper::close_all`]).
//! 4. **Written down before, struck out after.** What may be in the firewall is in the ledger before the firewall
//!    is asked, and leaves it only once the firewall has confirmed it gone: a change that failed part-way, a close
//!    answered No and what an earlier run left all stay written down, and go with the next close or the next start.
//! 5. **A name proves nothing.** On Windows the Public networks' rule counts as there only when the same script
//!    has read that it blocks everything of this program on Public networks; a blocking rule of the person's own
//!    that also covers other ports is left whole, and the server is reported as blocked.

use super::ServerKind;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The Windows Firewall group of every rule Shellglow makes for its servers, and the start of each one's name.
pub const GROUP: &str = "Shellglow servers";
/// nftables: the chain Shellglow keeps its servers' ports in, inside the person's own `inet filter` table.
const NFT_CHAIN: &str = "shellglow_servers";
/// ufw: the comment on each of Shellglow's rules, written out in [`UFW_OPEN`] and [`UFW_CLEAN`] (the tests check
/// they say exactly this).
#[cfg(test)]
const UFW_COMMENT: &str = "shellglow-server";
/// The first line of the ledger.
const LEDGER_HEAD: &str = "shellglow-firewall 1";

/// The tools, by their full paths: never one found in the current folder or on the PATH.
const PKEXEC: &str = "/usr/bin/pkexec";
/// The administrator's shell, only ever given [`NFT_RESET`], [`UFW_OPEN`] or [`UFW_CLEAN`]: fixed text, with the
/// tool and what to do as its arguments.
const SH: &str = "/bin/sh";
const FIREWALL_CMD: [&str; 2] = ["/usr/bin/firewall-cmd", "/bin/firewall-cmd"];
const UFW: [&str; 3] = ["/usr/sbin/ufw", "/usr/bin/ufw", "/sbin/ufw"];
const NFT: [&str; 3] = ["/usr/sbin/nft", "/usr/bin/nft", "/sbin/nft"];
const SYSTEMCTL: [&str; 2] = ["/usr/bin/systemctl", "/bin/systemctl"];
const UFW_CONF: &str = "/etc/ufw/ufw.conf";
const NFT_CONF: &str = "/etc/nftables.conf";
/// Where Fedora and RHEL keep it.
const NFT_SYSCONFIG: &str = "/etc/sysconfig/nftables.conf";
/// Every ruleset nftables may load at start.
const NFT_CONFS: [&str; 2] = [NFT_CONF, NFT_SYSCONFIG];
/// The largest file [`Runner::read`] reads: a ruleset or a setting, never more.
pub const MAX_READ: u64 = 1 << 20;
/// Changes on each start of Linux: run-time rules from another start are gone already.
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    Tcp,
    Udp,
}

impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tcp => "TCP",
            Self::Udp => "UDP",
        }
    }
    /// Its number in an IP packet, which Windows may show in a rule in place of the name.
    fn number(self) -> u8 {
        match self {
            Self::Tcp => 6,
            Self::Udp => 17,
        }
    }
    fn lower(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
    /// What the server's clients reach it with; none for one that listens nowhere.
    fn of(kind: ServerKind) -> Option<Self> {
        match kind {
            ServerKind::Http | ServerKind::Ftp | ServerKind::Ssh | ServerKind::Telnet | ServerKind::Iperf => {
                Some(Self::Tcp)
            }
            ServerKind::Tftp | ServerKind::Dns | ServerKind::Dhcp | ServerKind::Ntp | ServerKind::Syslog => {
                Some(Self::Udp)
            }
            ServerKind::Cron => None,
        }
    }
}

/// One way in that a server needs: a protocol and a port, or a range of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Opening {
    pub kind: ServerKind,
    pub protocol: Protocol,
    pub first: u16,
    pub last: u16,
}

impl Opening {
    /// `8080`, or `50100<between>50199` for a range.
    pub fn ports(&self, between: &str) -> String {
        if self.first == self.last {
            self.first.to_string()
        } else {
            format!("{}{between}{}", self.first, self.last)
        }
    }
    /// The Windows rule's name: fixed words and numbers, nothing anyone typed.
    pub fn rule_name(&self) -> String {
        format!("{GROUP}: {} {} {}", self.kind.name(), self.protocol.name(), self.ports("-"))
    }
    /// Whether both are the same thing in the firewall: the same ports of the same protocol, whatever server
    /// each is for.
    fn same_way_in(&self, other: &Self) -> bool {
        (self.protocol, self.first, self.last) == (other.protocol, other.first, other.last)
    }
    /// `TCP 8080`, as people read it.
    pub fn words(&self) -> String {
        format!("{} {}", self.protocol.name(), self.ports("-"))
    }
}

/// What a server listening on `port` needs let in. Nothing for a server that listens nowhere, or on a port the
/// system picks (known only once it listens).
pub fn openings(kind: ServerKind, port: u16) -> Vec<Opening> {
    let Some(protocol) = Protocol::of(kind) else { return Vec::new() };
    if port == 0 {
        return Vec::new();
    }
    let mut out = vec![Opening { kind, protocol, first: port, last: port }];
    // FTP's files come on ports of their own (passive mode), from a fixed range when others may connect.
    if kind == ServerKind::Ftp {
        let (first, last) = super::FTP_PASSIVE;
        out.push(Opening { kind, protocol, first, last });
    }
    out
}

/// The firewall in charge on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Windows,
    Firewalld,
    Ufw,
    Nftables,
    /// A firewall that may keep others out, which Shellglow can't change safely (rules of the person's own, or
    /// iptables, whose rules only the administrator can read).
    Unmanaged,
    /// None on: nothing keeps other computers out.
    None,
}

impl System {
    fn id(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Firewalld => "firewalld",
            Self::Ufw => "ufw",
            Self::Nftables => "nftables",
            Self::Unmanaged => "unmanaged",
            Self::None => "none",
        }
    }
    fn from_id(id: &str) -> Option<Self> {
        [Self::Windows, Self::Firewalld, Self::Ufw, Self::Nftables].into_iter().find(|s| s.id() == id)
    }
    /// Whether Shellglow opens and closes its servers' ports in it.
    pub fn is_managed(self) -> bool {
        matches!(self, Self::Windows | Self::Firewalld | Self::Ufw | Self::Nftables)
    }
}

/// Why the firewall wasn't changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The administrator's question was answered No (or closed).
    SaidNo,
    /// No one could be asked, or this account may not ask (polkit refused, no pkexec).
    NotAllowed,
    /// The change was tried and failed (a rule the organisation set, a firewall changed meanwhile...).
    Failed,
}

/// Whether other computers can reach a server once it listens for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Its ports are let in, until it stops.
    Opened,
    /// No firewall is on: nothing had to change.
    NoFirewall,
    /// A firewall Shellglow can't change may keep them out.
    Unmanaged,
    /// It listens nowhere, or on a port not known yet.
    NothingToOpen,
    /// A rule of the person's own (ufw's DENY or REJECT) keeps others out of its port. Left as it is: Shellglow
    /// adds nothing beside it.
    Blocked,
}

/// What Windows Firewall says, read without an administrator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Every network the computer is on is Public, where Shellglow's rules don't apply.
    pub public_only: bool,
    /// Rules that let other computers reach every port of this program, even when no server runs: Shellglow's
    /// earlier rule, or one Windows made when its own question was answered "Allow".
    pub wide: u32,
    /// The organisation's policy blocks this program, or ignores rules made on this computer.
    pub organisation: bool,
}

/// What a program printed and how it ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Runs programs and reads files for the [`Keeper`]; a fake one in tests.
pub trait Runner: Send + Sync {
    /// Run `command` to its end, with `input` on its standard input.
    fn run(&self, command: Command, input: Option<&str>) -> std::io::Result<Ran>;
    /// A small regular file's text. `NotFound` when there is no such file; any other error (not a regular file,
    /// larger than [`MAX_READ`], unreadable) means it may be there but can't be read.
    fn read(&self, path: &Path) -> std::io::Result<String>;
    fn exists(&self, path: &Path) -> bool;
}

/// The real one.
pub struct SystemRunner;

/// Bound read-only probes. Elevated changes must be observed to completion: abandoning their wrapper could
/// leave a privileged child opening a port after its ledger was cleared (ADR 0024).
const RUN_LIMIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);
const WAIT_FOR_ADMIN: &str = "SHELLGLOW_FIREWALL_WAIT_FOR_ADMIN";

/// Bound probes, including pipe reads and writes. Elevated changes are explicitly marked to wait for completion.
fn run_within(mut command: Command, input: Option<&str>, limit: std::time::Duration) -> std::io::Result<Ran> {
    use std::io::Read;
    let elevated = command.get_envs().any(|(key, value)| key == WAIT_FOR_ADMIN && value.is_some());
    // In a Flatpak, the computer's programs, started outside it (ADR 0017, item 7). A change as the administrator is
    // not stopped with Shellglow: its end is always waited for, so its ledger is right (ADR 0024).
    let outside = match elevated {
        true => shellglow_osbind::host::lasting(&command)?,
        false => shellglow_osbind::host::outside_of(&command)?,
    };
    if let Some(outside) = outside {
        command = outside;
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = command.spawn()?;
    // Read as it comes, so a program that says a lot never waits on a full pipe.
    fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut all);
            }
            all
        })
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let input = input.map(str::to_owned);
    let stdin = child.stdin.take();
    let wrote = std::thread::spawn(move || match (input, stdin) {
        (Some(text), Some(mut stdin)) => {
            use std::io::Write;
            stdin.write_all(text.as_bytes())
        }
        _ => Ok(()),
    });
    let until = std::time::Instant::now() + limit;
    let mut exited = None;
    let status = loop {
        if exited.is_none() {
            exited = child.try_wait()?;
        }
        if let Some(status) = exited
            && out.is_finished()
            && err.is_finished()
            && wrote.is_finished()
        {
            break status;
        }
        if !elevated && std::time::Instant::now() >= until {
            let _ = child.kill();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            // Its readers are left to end with whatever still holds the pipes.
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "took too long"));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    wrote.join().map_err(|_| std::io::Error::other("the input writer stopped"))??;
    let text = |h: std::thread::JoinHandle<Vec<u8>>| {
        String::from_utf8_lossy(&h.join().unwrap_or_default()).into_owned()
    };
    Ok(Ran { code: status.code(), out: text(out), err: text(err) })
}

impl Runner for SystemRunner {
    fn run(&self, command: Command, input: Option<&str>) -> std::io::Result<Ran> {
        run_within(command, input, RUN_LIMIT)
    }
    fn read(&self, path: &Path) -> std::io::Result<String> {
        use std::io::{Error, ErrorKind, Read};
        // In a Flatpak, the computer's `/etc` is at `/run/host/etc`; its other folders aren't there, so a file in
        // one may be there but can't be read (ADR 0017, item 8).
        let mapped = shellglow_osbind::host::system_file(path);
        if shellglow_osbind::host::sandboxed() && mapped == path && !path.starts_with("/proc") {
            return Err(Error::new(ErrorKind::PermissionDenied, "outside the sandbox"));
        }
        // A link there leads to the sandbox's files, not the computer's: unreadable, never taken for no file.
        if shellglow_osbind::host::through_a_link(&mapped) {
            return Err(Error::new(ErrorKind::PermissionDenied, "a link the sandbox can't follow"));
        }
        let path = mapped.as_path();
        // Looked at before it is opened: opening a named pipe (FIFO) would wait for a writer.
        if !std::fs::metadata(path)?.is_file() {
            return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
        }
        let file = std::fs::File::open(path)?;
        // Replaced between the look and the opening: still only a regular file is read.
        if !file.metadata()?.is_file() {
            return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
        }
        let mut text = String::new();
        file.take(MAX_READ + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX_READ {
            return Err(Error::new(ErrorKind::InvalidData, "too large"));
        }
        Ok(text)
    }
    fn exists(&self, path: &Path) -> bool {
        if shellglow_osbind::host::sandboxed() {
            return shellglow_osbind::host::is_program(path);
        }
        path.exists()
    }
}

/// Which system's ways the [`Keeper`] follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    Other,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

/// One thing in the firewall that lets a port in: the object the [`Keeper`] counts claims on. It is the port and
/// protocol that make it one, whatever server it was made for: two servers on one port share it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    /// What it lets in. Its kind is the server it was made for, which names it on Windows and in the ledger; a
    /// server of another kind that takes the port over shares the rule under that name.
    opening: Opening,
    /// Shellglow made it: one that was there already (the person's own rule) is never taken away.
    ours: bool,
    /// ufw: which of its IPv4 and IPv6 rules Shellglow added.
    half: Half,
    /// A rule of the person's own keeps others out of the port all the same ([`Reach::Blocked`]).
    blocked: bool,
    /// The starts that need it ([`Lease`]). It goes from the firewall only once none is left.
    leases: Vec<u64>,
}

impl Rule {
    fn new(opening: Opening, ours: bool) -> Self {
        Self { opening, ours, half: Half::Both, blocked: false, leases: Vec::new() }
    }
}

/// One start's claim on the ways in it asked for ([`Keeper::open`]). Whoever started the server keeps it and gives
/// it back once the server no longer listens ([`Keeper::release`]): nothing else takes a rule away under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Lease(u64);

/// A stretch of time in which other computers were let connect ([`Keeper::epoch`]). It ends when they no longer are
/// ([`Keeper::turn_away`]) and when Shellglow quits ([`Keeper::quit`]): a start that began in it is turned away
/// from then on, also when they are let connect again meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Epoch(u64);

/// What a [`Lease`] is for.
#[derive(Clone, Copy, Debug)]
struct Claim {
    kind: ServerKind,
    epoch: u64,
}

/// What [`Keeper::open`] gives a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Opened {
    pub reach: Reach,
    /// To give back when the server no longer listens, whatever `reach` says.
    pub lease: Lease,
}

/// Why [`Keeper::open`] gave no lease.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Other computers may no longer connect, or Shellglow is quitting: the start's [`Epoch`] is over. Nothing
    /// was asked of the firewall.
    TurnedAway,
    Trouble(Trouble),
}

/// Of ufw's rule for any address, which part: it keeps one for IPv4 and one for IPv6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Half {
    Both,
    V4,
    V6,
}

impl Half {
    /// "Any address" for this part, as ufw takes it.
    fn any(self) -> &'static str {
        match self {
            Self::Both => "any",
            Self::V4 => "0.0.0.0/0",
            Self::V6 => "::/0",
        }
    }
    /// As the ledger writes it after an opening; nothing for both.
    fn word(self) -> Option<&'static str> {
        match self {
            Self::Both => None,
            Self::V4 => Some("v4"),
            Self::V6 => Some("v6"),
        }
    }
}

#[derive(Default)]
struct State {
    system: Option<System>,
    /// What is in the firewall for the servers now, as far as Shellglow knows.
    rules: Vec<Rule>,
    /// Every claim not given back yet, by its lease's number.
    leases: BTreeMap<u64, Claim>,
    /// How many leases were given: the next one's number.
    given: u64,
    /// Which [`Epoch`] is current.
    epoch: u64,
    /// Shellglow is quitting: no lease is given any more.
    quitting: bool,
    /// nftables: the handle of the rule that jumps to Shellglow's chain.
    jump: Option<u64>,
    /// ufw: rules an earlier run left pending, which an inactive ufw couldn't show: kept written down for a
    /// later start.
    kept: Vec<Opening>,
    /// Windows: rules that may be there without Shellglow knowing (a change that failed part-way, what an
    /// earlier run left and couldn't take away). Written down, and taken away with the next close.
    doubt: Vec<Opening>,
    /// Windows: the Public networks' rule may be there. Written down before it is made, until it is known gone.
    public: bool,
    /// What an earlier run left open in this firewall and this one couldn't close (not Windows, whose leftovers
    /// are `doubt`): kept written down for the next start.
    left: Option<(System, Vec<(Opening, Half)>)>,
    /// The ledger an earlier run left was read ([`Keeper::recall`]): from then on the file is this run's.
    recalled: bool,
}

impl State {
    fn rule(&self, o: &Opening) -> Option<&Rule> {
        self.rules.iter().find(|r| r.opening.same_way_in(o))
    }
    /// The rules the servers of this kind have a claim on.
    fn rules_of(&self, kind: ServerKind) -> impl Iterator<Item = &Rule> {
        let claimed =
            move |r: &&Rule| r.leases.iter().any(|id| self.leases.get(id).is_some_and(|c| c.kind == kind));
        self.rules.iter().filter(claimed)
    }
    fn current(&self, epoch: Epoch) -> bool {
        !self.quitting && self.epoch == epoch.0
    }
}

/// Opens and closes the firewall for the servers. Each change may wait for an administrator's answer: call it off
/// the window's thread. Reading what is open ([`Keeper::is_open`], [`Keeper::known_system`]) never waits.
pub struct Keeper {
    runner: Arc<dyn Runner>,
    os: Os,
    program: PathBuf,
    ledger: PathBuf,
    /// One change at a time.
    work: Mutex<()>,
    state: Mutex<State>,
}

impl Keeper {
    pub fn new(runner: Arc<dyn Runner>, os: Os, program: PathBuf, ledger: PathBuf) -> Self {
        Self { runner, os, program, ledger, work: Mutex::default(), state: Mutex::default() }
    }

    /// For this computer and this program; what was opened is written to `ledger`.
    pub fn for_this_computer(ledger: PathBuf) -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        Self::new(Arc::new(SystemRunner), Os::current(), program, ledger)
    }

    /// This program's path couldn't be found ([`std::env::current_exe`] failed).
    fn no_program(&self) -> bool {
        self.program.as_os_str().is_empty()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn one_at_a_time(&self) -> MutexGuard<'_, ()> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The firewall in charge, if [`Keeper::system`] has looked already.
    pub fn known_system(&self) -> Option<System> {
        self.state().system
    }

    /// The firewall in charge. The first time, it asks the system (a second at most).
    pub fn system(&self) -> System {
        if let Some(s) = self.known_system() {
            return s;
        }
        let found = match self.os {
            // Rules are for this program: without its path none can be made, or told apart from others.
            Os::Windows if self.no_program() => System::Unmanaged,
            Os::Windows => System::Windows,
            Os::Linux => self.detect_linux(),
            Os::Other => System::None,
        };
        self.state().system = Some(found);
        found
    }

    /// Whether the ways in for this server are open now (none of them blocked by a rule of the person's own).
    pub fn is_open(&self, kind: ServerKind) -> bool {
        let st = self.state();
        st.rules_of(kind).next().is_some() && !st.rules_of(kind).any(|r| r.blocked)
    }

    /// Whether a server of this kind has a claim on a way in, open or kept out by a rule of the person's own.
    pub fn holds(&self, kind: ServerKind) -> bool {
        self.state().rules_of(kind).next().is_some()
    }

    /// Whether a rule of the person's own keeps others out of one of this server's ports ([`Reach::Blocked`]).
    pub fn is_blocked(&self, kind: ServerKind) -> bool {
        self.state().rules_of(kind).any(|r| r.blocked)
    }

    fn find(&self, paths: &[&str]) -> Option<PathBuf> {
        paths.iter().map(PathBuf::from).find(|p| self.runner.exists(p))
    }

    fn detect_linux(&self) -> System {
        if let Some(tool) = self.find(&FIREWALL_CMD) {
            let mut c = Command::new(tool);
            c.arg("--state");
            if self.runner.run(c, None).is_ok_and(|r| r.out.trim() == "running") {
                return System::Firewalld;
            }
        }
        if self.find(&UFW).is_some() && self.runner.read(Path::new(UFW_CONF)).is_ok_and(|t| ufw_enabled(&t)) {
            return System::Ufw;
        }
        let states = self
            .find(&SYSTEMCTL)
            .and_then(|s| {
                let mut c = Command::new(s);
                c.args(["is-active", "nftables", "iptables", "ip6tables", "netfilter-persistent"]);
                self.runner.run(c, None).ok()
            })
            .map(|r| r.out)
            .unwrap_or_default();
        let mut states = states.lines().map(str::trim);
        let nft_on = states.next() == Some("active");
        let others_on = states.any(|s| s == "active");
        if nft_on {
            let (conf, unreadable) = self.nft_saved();
            match nft_conf(&conf) {
                // What it loads can't be read: it may keep others out, in ways Shellglow doesn't know.
                _ if unreadable => return System::Unmanaged,
                NftConf::Drops if self.find(&NFT).is_some() => return System::Nftables,
                NftConf::Accepts if !others_on => return System::None,
                _ => return System::Unmanaged,
            }
        }
        if others_on { System::Unmanaged } else { System::None }
    }

    fn boot_id(&self) -> Option<String> {
        if self.os != Os::Linux {
            return None;
        }
        self.runner.read(Path::new(BOOT_ID)).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }

    /// The stretch of time that is current: taken when a start is asked for, and given to [`Keeper::open`] with
    /// it. Never waits.
    pub(crate) fn epoch(&self) -> Epoch {
        Epoch(self.state().epoch)
    }

    /// Other computers may no longer connect: the current [`Epoch`] ends. Every start that began in it is turned
    /// away from now on ([`Keeper::open`] gives it no lease, and a lease it has is no longer honoured), also when
    /// other computers are let connect again before it gets there. Nothing is closed here: each lease is given
    /// back by whoever has it, once its server no longer listens. Never waits.
    pub(crate) fn turn_away(&self) {
        let mut st = self.state();
        st.epoch = st.epoch.saturating_add(1);
    }

    /// Shellglow is quitting: no lease is given from now on, and none is honoured. [`Keeper::close_all`] then
    /// takes away everything, whatever was asked for and whenever. Never waits.
    pub(crate) fn quit(&self) {
        self.state().quitting = true;
    }

    /// Whether a start that began in `epoch` may still listen for other computers.
    pub(crate) fn is_current(&self, epoch: Epoch) -> bool {
        self.state().current(epoch)
    }

    /// Whether this lease still stands: it wasn't given back, and its [`Epoch`] is not over. A server whose lease
    /// is no longer honoured must stop, and give the lease back.
    pub(crate) fn honours(&self, lease: Lease) -> bool {
        let st = self.state();
        st.leases.get(&lease.0).is_some_and(|c| st.current(Epoch(c.epoch)))
    }

    /// Whether the rule comes before the server listens: Windows asks by itself when a program listens for other
    /// computers with no rule for it. Elsewhere the server listens first, so a port in use asks nothing.
    pub(crate) fn opens_first(&self) -> bool {
        self.os == Os::Windows
    }

    /// Let other computers reach the server `kind` listening on `port`, for this program, for a start that began
    /// in `epoch`: one question for an administrator's yes, and none when every way in it needs is there already
    /// (another server's, which it then shares). The lease is the start's claim on them: they stay until it is
    /// given back ([`Keeper::release`]), whatever else is closed meanwhile.
    ///
    /// # Errors
    /// [`Refused::TurnedAway`] when `epoch` is over, before the firewall is asked or by the time it answered: what
    /// was made then has no claim on it, and goes with the close that follows the turning away (it waits its turn
    /// behind this change). [`Refused::Trouble`] when the firewall wasn't changed.
    pub(crate) fn open(&self, kind: ServerKind, port: u16, epoch: Epoch) -> Result<Opened, Refused> {
        let wanted = openings(kind, port);
        let _one = self.one_at_a_time();
        // Asked once this change has its turn: it may have waited long for it.
        if !self.is_current(epoch) {
            return Err(Refused::TurnedAway);
        }
        let reach = if wanted.is_empty() {
            Reach::NothingToOpen
        } else {
            match self.system() {
                System::None => Reach::NoFirewall,
                System::Unmanaged => Reach::Unmanaged,
                system => {
                    self.recall();
                    self.open_these(system, &wanted).map_err(Refused::Trouble)?
                }
            }
        };
        let mut st = self.state();
        if !st.current(epoch) {
            return Err(Refused::TurnedAway);
        }
        st.given = st.given.saturating_add(1);
        let id = st.given;
        st.leases.insert(id, Claim { kind, epoch: epoch.0 });
        let mut blocked = false;
        for rule in st.rules.iter_mut().filter(|r| wanted.iter().any(|o| o.same_way_in(&r.opening))) {
            rule.leases.push(id);
            blocked |= rule.blocked;
        }
        let reach = if blocked && reach == Reach::Opened { Reach::Blocked } else { reach };
        Ok(Opened { reach, lease: Lease(id) })
    }

    /// Make what of `wanted` isn't in the firewall yet. Each rule made is known from then on, with no claim on it
    /// until [`Keeper::open`] gives its lease.
    fn open_these(&self, system: System, wanted: &[Opening]) -> Result<Reach, Trouble> {
        let (new, stale) = {
            let st = self.state();
            let new: Vec<Opening> = wanted.iter().filter(|o| st.rule(o).is_none()).copied().collect();
            // A block found over a way in that is there already may be gone since: it is looked at again
            // rather than passed on to the server that shares it (only Windows' can be read without asking).
            let stale =
                system == System::Windows && wanted.iter().any(|o| st.rule(o).is_some_and(|r| r.blocked));
            (new, stale)
        };
        if new.is_empty() {
            if stale {
                self.reread_blocks(wanted, &[]);
            }
            return Ok(Reach::Opened);
        }
        let done = match system {
            System::Windows => self.windows_open(&new).map(|kept| {
                if kept || stale {
                    self.reread_blocks(wanted, if kept { &new } else { &[] });
                }
                Reach::Opened
            }),
            System::Firewalld => self.firewalld_change(true, &new).map(|()| Reach::Opened),
            System::Ufw => self.ufw_open(&new),
            System::Nftables => self.nft_open(&new).map(|()| Reach::Opened),
            System::Unmanaged | System::None => Ok(Reach::Opened),
        };
        self.save(&[]);
        done
    }

    /// Give these leases back, once their servers no longer listen: one question for an administrator's yes for
    /// everything that goes with them. A rule goes only when no lease claims it any more; one another server still
    /// needs stays, and on Windows the Public networks' rule stays with it. A rule that was there before Shellglow
    /// asked is never taken away. A lease given back already is fine.
    ///
    /// # Errors
    /// When the firewall wasn't changed. The leases are given back all the same: what couldn't be taken away
    /// stays known and written down, and goes with the next close, at quitting or at the next start.
    pub(crate) fn release(&self, leases: &[Lease]) -> Result<(), Trouble> {
        let _one = self.one_at_a_time();
        {
            let mut st = self.state();
            for lease in leases {
                st.leases.remove(&lease.0);
            }
            for rule in &mut st.rules {
                rule.leases.retain(|id| !leases.iter().any(|l| l.0 == *id));
            }
        }
        self.sweep()
    }

    /// Close every way in Shellglow opened, whoever has a lease on it (at quitting, after [`Keeper::quit`] and once
    /// the servers have stopped).
    ///
    /// # Errors
    /// When the firewall wasn't changed: everything stays written down for the next start.
    pub(crate) fn close_all(&self) -> Result<(), Trouble> {
        let _one = self.one_at_a_time();
        {
            let mut st = self.state();
            st.leases.clear();
            for rule in &mut st.rules {
                rule.leases.clear();
            }
        }
        self.sweep()
    }

    /// Take away every rule no lease claims: called with the turn taken ([`Keeper::one_at_a_time`]).
    fn sweep(&self) -> Result<(), Trouble> {
        let (unclaimed, system, more) = {
            let mut st = self.state();
            // One that was there before Shellglow asked is only forgotten.
            st.rules.retain(|r| r.ours || !r.leases.is_empty());
            let unclaimed: Vec<Opening> =
                st.rules.iter().filter(|r| r.leases.is_empty()).map(|r| r.opening).collect();
            // Windows: what may be there without Shellglow knowing goes too.
            let more = st.system == Some(System::Windows)
                && (!st.doubt.is_empty() || (st.public && st.rules.is_empty()));
            (unclaimed, st.system, more)
        };
        if unclaimed.is_empty() && !more {
            self.save(&[]);
            return Ok(());
        }
        let done = match system {
            Some(System::Windows) => self.windows_close(&unclaimed),
            Some(System::Firewalld) => self.firewalld_change(false, &unclaimed),
            Some(System::Ufw) => self.ufw_close(&unclaimed),
            Some(System::Nftables) => self.nft_close(&unclaimed),
            _ => Ok(()),
        };
        self.save(&[]);
        done
    }

    /// Read, once, what an earlier run left written down, before this run writes the ledger for itself: what that
    /// run opened and nothing has closed yet stays written down with this run's own.
    fn recall(&self) {
        if std::mem::replace(&mut self.state().recalled, true) {
            return;
        }
        if let Some(left) = std::fs::read_to_string(&self.ledger).ok().as_deref().and_then(Ledger::parse) {
            self.keep_left(left);
        }
    }

    /// Keep what an earlier run left and nothing has closed. On Windows its rules, and the Public networks' one,
    /// may be there: they go with this run's next close. Elsewhere they stay written down for the next start, but
    /// not firewalld's from another start of Linux: those are gone, and written down again as this start's they
    /// would take away a port the person has opened since.
    fn keep_left(&self, left: Ledger) {
        if left.system == System::Firewalld && (left.boot.is_none() || left.boot != self.boot_id()) {
            return;
        }
        let mut st = self.state();
        if left.system == System::Windows {
            if self.os == Os::Windows {
                for o in left.openings() {
                    if !st.doubt.iter().any(|d| d.rule_name() == o.rule_name()) {
                        st.doubt.push(o);
                    }
                }
                st.public = true;
            }
            return;
        }
        for o in left.pending {
            if !st.kept.contains(&o) {
                st.kept.push(o);
            }
        }
        st.left = Some((left.system, left.open));
    }

    /// Whether an earlier run may have left a way in open (it ended before closing it).
    pub fn has_leftovers(&self) -> bool {
        self.ledger.exists()
    }

    /// Close what an earlier run left open, as its ledger says. Run before any server starts.
    ///
    /// # Errors
    /// When it couldn't be closed. What that run left stays written down, also once this run writes the ledger for
    /// itself ([`Keeper::recall`]).
    pub fn clean_leftovers(&self) -> Result<(), Trouble> {
        let _one = self.one_at_a_time();
        if self.state().recalled {
            // A server asked for a way in first: the ledger is this run's by now, with what the earlier run left
            // kept in it. On Windows that goes with any close; elsewhere it waits for the next start.
            return self.sweep();
        }
        let Some(left) = std::fs::read_to_string(&self.ledger).ok().as_deref().and_then(Ledger::parse) else {
            let _ = std::fs::remove_file(&self.ledger);
            return Ok(());
        };
        let same_boot = left.boot.is_some() && left.boot == self.boot_id();
        let mut kept = Vec::new();
        let done = match left.system {
            // Without this program's path its rules can't be found: they stay written down.
            System::Windows if self.no_program() => Err(Trouble::Failed),
            // Nothing is open in this run yet: every rule of the group for this program is a leftover.
            System::Windows => windows_outcome(
                self.runner.run(self.windows(&close_script(&self.program, None, false)), None),
            ),
            System::Firewalld if same_boot && !left.open.is_empty() => {
                self.firewalld_run(false, &left.openings()).map(drop)
            }
            // One question for all of it: ufw's list (when something is pending) and every delete, in one script
            // ([`UFW_CLEAN`]). What was written down before ufw answered is Shellglow's only if ufw shows it with
            // Shellglow's comment; an inactive ufw lists no rules, so a pending one can't be told from the person's
            // own: it stays written down until a start where ufw can show it. A rule found gone already counts as
            // deleted; any other failure keeps everything written down, to be tried again (deleting what is gone
            // already then counts as done).
            System::Ufw if left.open.is_empty() && left.pending.is_empty() => Ok(()),
            System::Ufw => {
                let open = left.open.iter().map(|(o, half)| ("open", *o, *half));
                let pending = left.pending.iter().map(|o| ("pending", *o, Half::Both));
                self.ufw_clean(&open.chain(pending).collect::<Vec<_>>()).and_then(|ran| {
                    if ran.code != Some(0) {
                        return Err(Trouble::Failed);
                    }
                    if ran.out.lines().any(|l| l.trim() == "shellglow-ufw inactive") {
                        kept.clone_from(&left.pending);
                    }
                    Ok(())
                })
            }
            // Without nft there is nothing of nftables' to close.
            System::Nftables if self.find(&NFT).is_none() => Ok(()),
            // The jump's handle may never have been heard (Shellglow ended first), or be another rule's now: then
            // every jump to Shellglow's chain is found by listing the input chain.
            System::Nftables if same_boot => match left.jump {
                Some(jump) => match self.nft_run(&nft_close_batch(jump)) {
                    Err(Trouble::Failed) => self.nft_rebuild(&[]).map(drop),
                    other => other.map(drop),
                },
                None => self.nft_rebuild(&[]).map(drop),
            },
            // Another start of Linux: run-time rules are gone, and the handle means nothing now. Only a ruleset
            // saved while Shellglow's chain was in it brings the chain back; then its jumps are found by listing
            // the input chain. When the saved ruleset doesn't name the chain, nothing is asked.
            System::Nftables if !self.nft_saved_with_chain() => Ok(()),
            System::Nftables => self.nft_rebuild(&[]).map(drop),
            _ => Ok(()),
        };
        match done {
            // A Linux change that failed found nothing to close (its table loaded again, a rule deleted by hand).
            // nftables' failure is never taken as that: only finding no jump and no chain of Shellglow's is; nor is
            // ufw's, whose script tells a rule gone already apart from a delete that failed.
            Ok(()) => {}
            Err(Trouble::Failed)
                if !matches!(left.system, System::Windows | System::Nftables | System::Ufw) => {}
            // Still written down, as that run left it: asked again at the next start, and kept when this run
            // writes the ledger for itself meanwhile ([`Keeper::recall`]).
            Err(t) => return Err(t),
        }
        let _ = std::fs::remove_file(&self.ledger);
        if !kept.is_empty() {
            let boot = self.boot_id();
            self.write(&Ledger {
                system: System::Ufw,
                boot,
                jump: None,
                open: Vec::new(),
                pending: kept.clone(),
                public: false,
            });
        }
        self.state().kept = kept;
        self.save(&[]);
        Ok(())
    }

    /// What Windows Firewall says about this program. None elsewhere, or when it can't be read. Takes a few seconds.
    pub fn check(&self) -> Option<Reading> {
        if self.os != Os::Windows || self.no_program() {
            return None;
        }
        let ran = self.runner.run(powershell(&check_script(), &self.program), None).ok()?;
        read(&ran.out)
    }

    /// Take away the rules that let other computers reach every port of this program ([`Reading::wide`]).
    pub fn remove_wide(&self) -> Result<(), Trouble> {
        if self.os != Os::Windows || self.no_program() {
            return Err(Trouble::Failed);
        }
        let _one = self.one_at_a_time();
        windows_outcome(self.runner.run(self.windows(&wide_script(&self.program)), None))
    }

    /// Write down what Shellglow opened (and `extra`, about to be), so a crash can't leave it open for good.
    /// For ufw, `extra` is written as pending: a rule ufw may also have had already, closed after a crash only
    /// when ufw shows it with Shellglow's comment. The file goes only when nothing may be there any more: what a
    /// change may have left ([`State::doubt`]) and what an earlier run left ([`State::left`]) stay in it.
    fn save(&self, extra: &[Opening]) {
        let boot = self.boot_id();
        let st = self.state();
        let Some(system) = st.system.filter(|s| s.is_managed()) else { return };
        let (extra, pending) = if system == System::Ufw {
            (&[][..], extra.iter().chain(&st.kept).copied().collect())
        } else {
            (extra, Vec::new())
        };
        let windows = system == System::Windows;
        let mut open: Vec<(Opening, Half)> = st
            .rules
            .iter()
            .filter(|r| r.ours)
            .map(|r| (r.opening, r.half))
            .chain(extra.iter().map(|o| (*o, Half::Both)))
            .collect();
        let doubt = st.doubt.iter().filter(|_| windows).map(|o| (*o, Half::Both));
        let left = st.left.iter().filter(|(of, _)| *of == system).flat_map(|(_, open)| open.iter().copied());
        // One line for each thing in the firewall: a rule by its name on Windows, a port elsewhere.
        let same = |a: &Opening, b: &Opening| {
            if windows { a.rule_name() == b.rule_name() } else { a.same_way_in(b) }
        };
        for (o, half) in doubt.chain(left) {
            if !open.iter().any(|(known, _)| same(known, &o)) {
                open.push((o, half));
            }
        }
        let public = windows && st.public;
        if open.is_empty() && pending.is_empty() && st.jump.is_none() && !public {
            let _ = std::fs::remove_file(&self.ledger);
            return;
        }
        let ledger = Ledger { system, boot, jump: st.jump, open, pending, public };
        drop(st);
        self.write(&ledger);
    }

    /// Written whole or not at all; a ledger that can't be written only costs the clean-up after a crash.
    fn write(&self, ledger: &Ledger) {
        let fresh = self.ledger.with_extension("new");
        let written = std::fs::write(&fresh, ledger.text());
        if written.and_then(|()| shellglow_osbind::rename_over(&fresh, &self.ledger)).is_err() {
            let _ = std::fs::remove_file(&fresh);
        }
    }

    /// Now in the firewall, with no claim on it yet ([`Keeper::open`] gives the lease).
    fn hold(&self, made: impl IntoIterator<Item = Rule>) {
        self.state().rules.extend(made);
    }
    fn forget(&self, closed: &[Opening]) {
        self.state().rules.retain(|r| !closed.iter().any(|c| c.same_way_in(&r.opening)));
    }

    // ---- Windows ----

    /// PowerShell running `inner` as administrator, after Windows' question.
    fn windows(&self, inner: &str) -> Command {
        let mut command = powershell(&elevate_script(inner), &self.program);
        command.env(WAIT_FOR_ADMIN, "1");
        command
    }

    /// Which of these a blocking rule of this program keeps some or all computers out of, read without an
    /// administrator. None when it can't be read.
    fn blocked_openings(&self, list: &[Opening]) -> Option<Vec<bool>> {
        let ran = self.runner.run(powershell(&blocked_script(list), &self.program), None).ok()?;
        if ran.code != Some(0) {
            return None;
        }
        let said = ran.out.lines().find_map(|l| l.trim().strip_prefix("shellglow-blocked"))?;
        let places: Vec<usize> = said.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
        Some((0..list.len()).map(|at| places.contains(&at)).collect())
    }

    /// Look again at what blocks `list`, and mark its rules so. `suspects` are those the administrator's script
    /// said a block was left over: should the read find none of them blocked, its word stands.
    fn reread_blocks(&self, list: &[Opening], suspects: &[Opening]) {
        let Some(hits) = self.blocked_openings(list) else { return };
        let found = list.iter().zip(&hits).any(|(o, hit)| *hit && suspects.contains(o));
        if !suspects.is_empty() && !found {
            return;
        }
        let mut st = self.state();
        for (o, hit) in list.iter().zip(hits) {
            for rule in st.rules.iter_mut().filter(|r| r.opening.same_way_in(o)) {
                rule.blocked = hit;
            }
        }
    }

    /// Look again at a block over a running server's ways in, without asking anyone: the rules stay Shellglow's
    /// and the lease's, whatever is found. True when what is blocked has changed. Reads nothing unless something
    /// of this lease's was blocked. Takes a few seconds: call it off the window's thread.
    pub(crate) fn refresh(&self, lease: Lease) -> bool {
        let _one = self.one_at_a_time();
        let held: Vec<(Opening, bool)> = {
            let st = self.state();
            if st.system != Some(System::Windows) {
                return false;
            }
            let held = st.rules.iter().filter(|r| r.leases.contains(&lease.0));
            held.map(|r| (r.opening, r.blocked)).collect()
        };
        if !held.iter().any(|(_, blocked)| *blocked) {
            return false;
        }
        let list: Vec<Opening> = held.iter().map(|(o, _)| *o).collect();
        self.reread_blocks(&list, &[]);
        let st = self.state();
        held.iter().any(|(o, was)| st.rule(o).is_some_and(|r| r.blocked != *was))
    }

    /// [`Keeper::refresh`] each time `every` has passed, for as long as the lease is honoured: a block the person
    /// takes away, or narrows, while the server runs is then no longer said to keep others out. `changed` hears
    /// each time it did.
    pub(crate) async fn watch(
        self: Arc<Self>,
        lease: Lease,
        every: std::time::Duration,
        changed: impl Fn() + Send,
    ) {
        loop {
            tokio::time::sleep(every).await;
            if !self.honours(lease) {
                return;
            }
            let keeper = self.clone();
            if tokio::task::spawn_blocking(move || keeper.refresh(lease)).await.unwrap_or(false) {
                changed();
            }
        }
    }

    /// Make the rules for `new`, and the Public networks' one when it isn't there whole. A block of the person's
    /// own left over these ports marks them blocked ([`Reach::Blocked`]) and is said with `true`.
    fn windows_open(&self, new: &[Opening]) -> Result<bool, Trouble> {
        // Written down before Windows is asked, the Public networks' rule too: if Shellglow ends before it hears
        // back, or the change fails part-way, the next close or the next start still knows of them.
        let before = {
            let mut st = self.state();
            let before = (st.doubt.clone(), st.public);
            for o in new {
                if !st.doubt.iter().any(|d| d.rule_name() == o.rule_name()) {
                    st.doubt.push(*o);
                }
            }
            st.public = true;
            before
        };
        self.save(&[]);
        let ran = self.runner.run(self.windows(&open_script(&self.program, new)), None);
        let blocked = matches!(&ran, Ok(r) if r.code == Some(3));
        let done = if blocked { Ok(()) } else { windows_outcome(ran) };
        let mut st = self.state();
        match done {
            Ok(()) => {
                st.doubt.retain(|d| !new.iter().any(|o| o.rule_name() == d.rule_name()));
                // Still Shellglow's own rules when blocked: closing takes them away.
                st.rules.extend(new.iter().map(|o| Rule { blocked, ..Rule::new(*o, true) }));
                Ok(blocked)
            }
            // Answered No: the administrator's script never ran, so no more may be there than before.
            Err(Trouble::SaidNo) => {
                (st.doubt, st.public) = before;
                Err(Trouble::SaidNo)
            }
            // It ran, and failed somewhere: any of it may be there. It stays written down until a close has taken
            // it away.
            Err(t) => Err(t),
        }
    }

    /// Take away the rules for `unclaimed`, whatever may be there without Shellglow knowing, and, when no rule
    /// stays, the Public networks' one.
    fn windows_close(&self, unclaimed: &[Opening]) -> Result<(), Trouble> {
        let closing = |o: &Opening| unclaimed.iter().any(|c| c.same_way_in(o));
        let (names, last) = {
            let st = self.state();
            // Not one a rule in use is named as.
            let stray = |d: &&Opening| !st.rules.iter().any(|r| r.opening.rule_name() == d.rule_name());
            let names: Vec<Opening> =
                unclaimed.iter().chain(st.doubt.iter().filter(stray)).copied().collect();
            // The last one open takes the Public networks' rule with it.
            (names, st.rules.iter().all(|r| closing(&r.opening)))
        };
        windows_outcome(
            self.runner.run(self.windows(&close_script(&self.program, Some(&names), last)), None),
        )?;
        let mut st = self.state();
        st.rules.retain(|r| !closing(&r.opening));
        st.doubt.clear();
        if last {
            st.public = false;
        }
        Ok(())
    }

    // ---- Linux ----

    fn firewalld_run(&self, add: bool, list: &[Opening]) -> Result<Ran, Trouble> {
        let tool = self.find(&FIREWALL_CMD).ok_or(Trouble::Failed)?;
        linux_outcome(self.runner.run(pkexec(&tool, &firewalld_args(add, list)), None))
    }

    fn firewalld_change(&self, add: bool, list: &[Opening]) -> Result<(), Trouble> {
        let ran = self.firewalld_run(add, list)?;
        if add {
            let said = format!("{}\n{}", ran.out, ran.err);
            self.hold(list.iter().map(|o| Rule::new(*o, !already_enabled(&said, o))));
        } else {
            self.forget(list);
        }
        Ok(())
    }

    /// The administrator's shell running ufw's `script` ([`UFW_OPEN`], [`UFW_CLEAN`]): fixed text, with ufw's path
    /// and `words` (fixed words and numbers) as its arguments, never part of its text. What pkexec says is told
    /// apart; how the script ended is left to the caller.
    fn ufw_script(&self, script: &str, words: Vec<String>) -> Result<Ran, Trouble> {
        let tool = self.find(&UFW).ok_or(Trouble::Failed)?;
        let head =
            ["-c".to_string(), script.to_string(), "shellglow-ufw".into(), tool.to_string_lossy().into()];
        let args: Vec<String> = head.into_iter().chain(words).collect();
        elevated(self.runner.run(pkexec(Path::new(SH), &args), None))
    }

    /// Delete these rules of Shellglow's (`open`, by the part Shellglow added) and, when ufw shows them with
    /// Shellglow's comment, those written down before ufw answered (`pending`): one question for all of them.
    fn ufw_clean(&self, rules: &[(&str, Opening, Half)]) -> Result<Ran, Trouble> {
        let words = rules
            .iter()
            .flat_map(|(what, o, half)| {
                [(*what).to_string(), half.any().to_string(), o.protocol.lower().to_string(), o.ports(":")]
            })
            .collect();
        // How it ended is the caller's to read: which rules are gone is said even when one failed.
        self.ufw_script(UFW_CLEAN, words)
    }

    /// One question for every rule: ufw's list is read and each rule added, in one script ([`UFW_OPEN`]). All of
    /// them are written down (pending) before ufw is asked, so a crash while it waits can't leave one unknown, and
    /// again once heard.
    ///
    /// A rule the person has for the same port and protocol from any address, whatever it does, is left as it is
    /// and nothing is added: adding Shellglow's would make ufw rewrite theirs ("Rule updated") with Shellglow's
    /// comment, and a clean-up would then delete it. ALLOW and LIMIT let others in; DENY and REJECT keep them out
    /// ([`Reach::Blocked`]). While ufw is inactive nothing keeps other computers out, and nothing is added.
    fn ufw_open(&self, new: &[Opening]) -> Result<Reach, Trouble> {
        let words = new.iter().flat_map(|o| [o.protocol.lower().to_string(), o.ports(":")]).collect();
        self.save(new);
        // A No or a failure: `open` writes down again what is held.
        let ran = self.ufw_script(UFW_OPEN, words)?;
        let said = UfwSaid::read(&ran.out);
        if said.inactive && ran.code == Some(0) {
            return Ok(Reach::NoFirewall);
        }
        let mut blocked = false;
        for (n, o) in (1..).zip(new) {
            if said.held.contains(&n) {
                let lets_in = ufw_has(&said.status, o).is_none_or(UfwAction::lets_in);
                blocked |= !lets_in;
                self.hold([Rule { blocked: !lets_in, ..Rule::new(*o, false) }]);
            } else if let Some((_, out)) = said.added.iter().find(|(m, _)| *m == n) {
                let added = ufw_added(out);
                // "Rule updated" is never taken as Shellglow's, nor kept pending.
                let half = added.unwrap_or(Half::Both);
                self.hold([Rule { half, ..Rule::new(*o, added.is_some()) }]);
            }
        }
        if ran.code != Some(0) {
            return Err(Trouble::Failed);
        }
        Ok(if blocked { Reach::Blocked } else { Reach::Opened })
    }

    /// One question for all of them ([`UFW_CLEAN`]).
    fn ufw_close(&self, ours: &[Opening]) -> Result<(), Trouble> {
        let rules: Vec<(&str, Opening, Half)> = {
            let st = self.state();
            let half = |o: &Opening| st.rule(o).map_or(Half::Both, |r| r.half);
            ours.iter().map(|o| ("open", *o, half(o))).collect()
        };
        // Deleted by hand meanwhile counts as gone (the script tells it apart); a delete that failed otherwise
        // leaves its rule held, and written down, to be closed again.
        let ran = self.ufw_clean(&rules)?;
        if ran.code == Some(0) {
            self.forget(ours);
            return Ok(());
        }
        let gone = ufw_gone(&ran.out);
        let closed: Vec<Opening> =
            (1..).zip(ours).filter(|(n, _)| gone.contains(n)).map(|(_, o)| *o).collect();
        self.forget(&closed);
        Err(Trouble::Failed)
    }

    /// The rulesets nftables loads at start ([`NFT_CONFS`]), one after the other, and whether one of them is
    /// there but can't be read.
    fn nft_saved(&self) -> (String, bool) {
        let (mut text, mut unreadable) = (String::new(), false);
        for path in NFT_CONFS {
            match self.runner.read(Path::new(path)) {
                Ok(t) => {
                    text.push_str(&t);
                    text.push('\n');
                }
                Err(e) => unreadable |= e.kind() != std::io::ErrorKind::NotFound,
            }
        }
        (text, unreadable)
    }

    /// Whether the ruleset loaded at start ([`NFT_CONFS`], and the files it includes by a plain path) may hold
    /// Shellglow's chain. An include Shellglow can't follow (a pattern, a relative path, a file that includes more)
    /// counts as maybe, and so does a file that is there but can't be read.
    fn nft_saved_with_chain(&self) -> bool {
        let named = |text: &str| text.contains(NFT_CHAIN);
        let (conf, unreadable) = self.nft_saved();
        if unreadable || named(&conf) {
            return true;
        }
        nft_includes(&conf).into_iter().any(|inc| match inc {
            Some(path) => match self.runner.read(Path::new(&path)) {
                Ok(t) => named(&t) || t.contains("include"),
                Err(e) => e.kind() != std::io::ErrorKind::NotFound,
            },
            None => true,
        })
    }

    fn nft_run(&self, batch: &str) -> Result<Ran, Trouble> {
        let tool = self.find(&NFT).ok_or(Trouble::Failed)?;
        let args: Vec<String> = ["-e", "-a", "-f", "-"].map(String::from).into();
        linux_outcome(self.runner.run(pkexec(&tool, &args), Some(batch)))
    }

    /// Take every jump to Shellglow's chain out of the input chain, found by listing it, then the chain itself;
    /// then, unless `keep` is empty, make the chain again holding `keep`, jumped to once. All in one question.
    /// Gives the new jump's handle, when one was made and nft said it. Succeeds only when no jump and no chain
    /// of Shellglow's are left, but those it made.
    fn nft_rebuild(&self, keep: &[Opening]) -> Result<Option<u64>, Trouble> {
        let tool = self.find(&NFT).ok_or(Trouble::Failed)?;
        let mode = if keep.is_empty() { "close" } else { "open" };
        let tool = tool.to_string_lossy();
        let args: Vec<String> = ["-c", NFT_RESET, "shellglow-nft", &tool, mode].map(String::from).into();
        let batch = (!keep.is_empty()).then(|| nft_batch(keep, None));
        let ran = linux_outcome(self.runner.run(pkexec(Path::new(SH), &args), batch.as_deref()))?;
        Ok(if keep.is_empty() { None } else { nft_handle(&ran.out) })
    }

    /// Make Shellglow's chain hold exactly `keep` (none: take it away): by the jump's handle when it is known;
    /// when it isn't, or that fails (the chain went, or another jump points at it), by finding the jumps.
    /// Gives the jump's handle afterwards.
    fn nft_change(&self, jump: Option<u64>, keep: &[Opening]) -> Result<Option<u64>, Trouble> {
        let Some(jump) = jump else { return self.nft_rebuild(keep) };
        let batch = if keep.is_empty() { nft_close_batch(jump) } else { nft_batch(keep, Some(jump)) };
        match self.nft_run(&batch) {
            Ok(_) => Ok((!keep.is_empty()).then_some(jump)),
            Err(Trouble::Failed) => self.nft_rebuild(keep),
            Err(t) => Err(t),
        }
    }

    /// Note what a change left: the jump's handle, or, when it failed, that the handle can't be trusted. What
    /// was open still counts as open, to be closed.
    fn nft_after(&self, done: Result<Option<u64>, Trouble>) -> Result<(), Trouble> {
        match done {
            Ok(handle) => {
                self.state().jump = handle;
                Ok(())
            }
            Err(t) => {
                if t == Trouble::Failed {
                    self.state().jump = None;
                }
                Err(t)
            }
        }
    }

    /// Shellglow's chain holds every port open at once: it is written whole each time.
    fn nft_open(&self, new: &[Opening]) -> Result<(), Trouble> {
        let (jump, mut all) = {
            let st = self.state();
            (st.jump, st.rules.iter().map(|r| r.opening).collect::<Vec<_>>())
        };
        all.extend_from_slice(new);
        self.save(new);
        self.nft_after(self.nft_change(jump, &all))?;
        self.hold(new.iter().map(|o| Rule::new(*o, true)));
        // Written whole just now: nothing an earlier run left in it is there any more.
        self.state().left.take_if(|(of, _)| *of == System::Nftables);
        Ok(())
    }

    fn nft_close(&self, ours: &[Opening]) -> Result<(), Trouble> {
        let (jump, rest) = {
            let st = self.state();
            let closing = |o: &Opening| ours.iter().any(|c| c.same_way_in(o));
            let rest: Vec<Opening> = st.rules.iter().map(|r| r.opening).filter(|o| !closing(o)).collect();
            (st.jump, rest)
        };
        self.nft_after(self.nft_change(jump, &rest))?;
        self.forget(ours);
        Ok(())
    }
}

// ---- What was opened, written down ----

/// What Shellglow opened, kept in a file of its own until it is closed again.
#[derive(Debug, PartialEq, Eq)]
struct Ledger {
    system: System,
    boot: Option<String>,
    jump: Option<u64>,
    /// What was opened, and (ufw) which part of it.
    open: Vec<(Opening, Half)>,
    /// ufw: rules written down before ufw said whether it added them.
    pending: Vec<Opening>,
    /// Windows: the Public networks' rule may be there.
    public: bool,
}

fn kind_id(kind: ServerKind) -> String {
    format!("{kind:?}").to_lowercase()
}

impl Ledger {
    fn openings(&self) -> Vec<Opening> {
        self.open.iter().map(|(o, _)| *o).chain(self.pending.iter().copied()).collect()
    }

    fn text(&self) -> String {
        let mut s = format!("{LEDGER_HEAD}\nsystem {}\n", self.system.id());
        if let Some(b) = &self.boot {
            s.push_str(&format!("boot {b}\n"));
        }
        if let Some(j) = self.jump {
            s.push_str(&format!("jump {j}\n"));
        }
        if self.public {
            s.push_str("public\n");
        }
        for (o, half) in &self.open {
            let half = half.word().map_or(String::new(), |w| format!(" {w}"));
            s.push_str(&format!(
                "open {} {} {} {}{half}\n",
                kind_id(o.kind),
                o.protocol.lower(),
                o.first,
                o.last
            ));
        }
        for o in &self.pending {
            s.push_str(&format!(
                "pending {} {} {} {}\n",
                kind_id(o.kind),
                o.protocol.lower(),
                o.first,
                o.last
            ));
        }
        s
    }

    /// Strictly: a line that isn't understood counts for nothing.
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()?.trim() != LEDGER_HEAD {
            return None;
        }
        let (mut system, mut boot, mut jump, mut open, mut pending, mut public) =
            (None, None, None, Vec::new(), Vec::new(), false);
        let opening = |kind: &str, protocol: &str, first: &str, last: &str| {
            let kind = ServerKind::ALL.into_iter().find(|k| kind_id(*k) == kind)?;
            let protocol = [Protocol::Tcp, Protocol::Udp].into_iter().find(|p| p.lower() == protocol)?;
            let (first, last) = (first.parse::<u16>().ok()?, last.parse::<u16>().ok()?);
            (first > 0 && first <= last).then_some(Opening { kind, protocol, first, last })
        };
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["system", id] => system = System::from_id(id),
                ["boot", id] if id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') => {
                    boot = Some((*id).into())
                }
                ["jump", n] => jump = n.parse().ok(),
                ["public"] => public = true,
                ["open", kind, protocol, first, last, rest @ ..] => {
                    let half = match rest {
                        [] => Some(Half::Both),
                        [w] => [Half::V4, Half::V6].into_iter().find(|h| h.word() == Some(*w)),
                        _ => None,
                    };
                    if let (Some(o), Some(half)) = (opening(kind, protocol, first, last), half) {
                        open.push((o, half));
                    }
                }
                ["pending", kind, protocol, first, last] => {
                    pending.extend(opening(kind, protocol, first, last));
                }
                _ => {}
            }
        }
        Some(Self { system: system?, boot, jump, open, pending, public })
    }
}

// ---- Linux commands ----

/// `tool args...` as the administrator, after polkit's question. In English, so what it says can be read.
fn pkexec(tool: &Path, args: &[String]) -> Command {
    let mut c = Command::new(PKEXEC);
    c.arg(tool)
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env_remove("LANGUAGE")
        .env(WAIT_FOR_ADMIN, "1");
    c
}

/// pkexec says 126 when its question was answered No or closed, 127 when no one could be asked or it isn't allowed.
fn linux_outcome(ran: std::io::Result<Ran>) -> Result<Ran, Trouble> {
    elevated(ran).and_then(|r| if r.code == Some(0) { Ok(r) } else { Err(Trouble::Failed) })
}

/// What pkexec said (126, 127, or not there), told apart; any other ending is the program's own, for the caller.
fn elevated(ran: std::io::Result<Ran>) -> Result<Ran, Trouble> {
    match ran {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Trouble::NotAllowed),
        Err(_) => Err(Trouble::Failed),
        Ok(r) => match r.code {
            Some(126) => Err(Trouble::SaidNo),
            Some(127) => Err(Trouble::NotAllowed),
            _ => Ok(r),
        },
    }
}

/// firewalld: the ports, at run time only, in the default zone.
fn firewalld_args(add: bool, list: &[Opening]) -> Vec<String> {
    let verb = if add { "--add-port" } else { "--remove-port" };
    list.iter().map(|o| format!("{verb}={}/{}", o.ports("-"), o.protocol.lower())).collect()
}

/// Whether firewalld said this port was open before Shellglow asked (`ALREADY_ENABLED: 8080:tcp`).
fn already_enabled(said: &str, o: &Opening) -> bool {
    let what = format!("{}:{}", o.ports("-"), o.protocol.lower());
    said.lines().filter(|l| l.contains("ALREADY_ENABLED")).any(|l| {
        l.match_indices(&what).any(|(at, _)| {
            // `8080:tcp` isn't `18080:tcp`.
            l.get(..at).and_then(|b| b.chars().last()).is_none_or(|c| !c.is_ascii_digit() && c != '-')
        })
    })
}

/// The rule [`UFW_OPEN`] adds and [`UFW_CLEAN`] deletes, as ufw's arguments: what the scripts run, written out for
/// the tests.
#[cfg(test)]
fn ufw_rule(o: &Opening, half: Half) -> Vec<String> {
    let port = o.ports(":");
    let any = half.any();
    ["allow", "proto", o.protocol.lower(), "from", any, "to", any, "port", &port, "comment", UFW_COMMENT]
        .map(String::from)
        .into()
}
/// Exactly the rule that was added, comment and all: for IPv4 and IPv6, or the one of them Shellglow added.
#[cfg(test)]
fn ufw_delete_args(o: &Opening, half: Half) -> Vec<String> {
    std::iter::once("delete".to_string()).chain(ufw_rule(o, half)).collect()
}

/// Read by [`UFW_OPEN`] and [`UFW_CLEAN`] from `$status`, `ufw status`'s list: whether ufw says it is off.
/// Like `ufw_inactive`, the tests' measure.
macro_rules! ufw_inactive_sh {
    () => {
        r#"inactive() {
  printf '%s\n' "$status" | while read -r line; do
    [ "$line" = 'Status: inactive' ] && echo yes
  done
}
"#
    };
}

/// Run by the administrator's shell as `sh -c UFW_OPEN shellglow-ufw <ufw> [<tcp|udp> <port[:port]>]...`: reads
/// ufw's list once, then adds Shellglow's rule for each port and protocol unless the list has a rule of any kind
/// for it from any address (as [`ufw_has`] reads it). Says what it did in sections Rust reads ([`UfwSaid`]). Fixed
/// text: the tool, ports and protocols are its arguments, checked again here, never part of it.
const UFW_OPEN: &str = concat!(
    ufw_inactive_sh!(),
    r#"has() {
  printf '%s\n' "$status" | while read -r to a b c rest; do
    [ "$to" = "$1" ] || [ "$to" = "${1%/*}" ] || continue
    if [ "$a" = '(v6)' ]; then a=$b; b=$c; c=${rest%% *}; fi
    case "$a" in ALLOW|DENY|REJECT|LIMIT) ;; *) continue ;; esac
    [ "$b" = IN ] && b=$c
    [ "$b" = Anywhere ] && echo yes
  done
}
ufw="$1"
shift
status=$("$ufw" status) || exit 1
printf 'shellglow-ufw status\n%s\n' "$status"
if [ -n "$(inactive)" ]; then printf 'shellglow-ufw inactive\n'; exit 0; fi
n=0
while [ $# -ge 2 ]; do
  proto=$1
  port=$2
  shift 2
  n=$((n + 1))
  case "$proto" in tcp|udp) ;; *) exit 1 ;; esac
  case "$port" in ''|*[!0-9:]*) exit 1 ;; esac
  if [ -n "$(has "$port/$proto")" ]; then
    printf 'shellglow-ufw rule %s held\n' "$n"
    continue
  fi
  printf 'shellglow-ufw rule %s adding\n' "$n"
  "$ufw" allow proto "$proto" from any to any port "$port" comment shellglow-server || exit 1
  printf 'shellglow-ufw rule %s added\n' "$n"
done
[ $# -eq 0 ] || exit 1
exit 0
"#
);

/// Run by the administrator's shell as `sh -c UFW_CLEAN shellglow-ufw <ufw> [<open|pending> <any|0.0.0.0/0|::/0>
/// <tcp|udp> <port[:port]>]...`: deletes each `open` rule of Shellglow's as that part of it, and each `pending`
/// one only as ufw's list shows it with Shellglow's comment (as `ufw_listed`, the tests' measure, reads it). The
/// list is read only when something is pending; when ufw is off it says `shellglow-ufw inactive` and deletes
/// nothing pending. Each rule done with (deleted, found gone already: `Could not delete non-existent rule`, or a
/// pending one ufw doesn't show as Shellglow's) is said as `shellglow-ufw rule <n> gone`; any other failed delete
/// makes it end with 1, after trying the rest. Fixed text, as [`UFW_OPEN`].
const UFW_CLEAN: &str = concat!(
    ufw_inactive_sh!(),
    r#"listed() {
  want=$1
  printf '%s\n' "$status" | {
    v4=
    v6=
    set -f
    while read -r line; do
      case "$line" in *'# shellglow-server') ;; *) continue ;; esac
      set -- ${line%'# shellglow-server'}
      if [ $# -eq 3 ] && [ "$1" = "$want" ] && [ "$2" = ALLOW ] && [ "$3" = Anywhere ]; then v4=4; fi
      if [ $# -eq 5 ] && [ "$1" = "$want" ] && [ "$2" = '(v6)' ] && [ "$3" = ALLOW ] && [ "$4" = Anywhere ] \
        && [ "$5" = '(v6)' ]; then v6=6; fi
    done
    case "$v4$v6" in
      46) echo any ;;
      4) echo 0.0.0.0/0 ;;
      6) echo ::/0 ;;
    esac
  }
}
ufw="$1"
shift
look=no
for w in "$@"; do
  if [ "$w" = pending ]; then look=yes; fi
done
if [ "$look" = yes ]; then
  if status=$("$ufw" status); then
    if [ -n "$(inactive)" ]; then printf 'shellglow-ufw inactive\n'; look=no; fi
  else
    look=no
  fi
fi
n=0
failed=0
while [ $# -ge 4 ]; do
  what=$1
  any=$2
  proto=$3
  port=$4
  shift 4
  n=$((n + 1))
  case "$proto" in tcp|udp) ;; *) exit 1 ;; esac
  case "$port" in ''|*[!0-9:]*) exit 1 ;; esac
  case "$any" in any|0.0.0.0/0|::/0) ;; *) exit 1 ;; esac
  case "$what" in
    open) ;;
    pending)
      [ "$look" = yes ] || continue
      any=$(listed "$port/$proto")
      if [ -z "$any" ]; then printf 'shellglow-ufw rule %s gone\n' "$n"; continue; fi ;;
    *) exit 1 ;;
  esac
  if said=$("$ufw" delete allow proto "$proto" from "$any" to "$any" port "$port" comment shellglow-server 2>&1)
  then
    gone=yes
  else
    case "$said" in *'Could not delete non-existent rule'*) gone=yes ;; *) gone=no ;; esac
  fi
  printf '%s\n' "$said"
  if [ "$gone" = yes ]; then printf 'shellglow-ufw rule %s gone\n' "$n"; else failed=1; fi
done
[ $# -eq 0 ] || exit 1
exit "$failed"
"#
);

/// Which rules (counted from 1) [`UFW_CLEAN`] said are gone: deleted, found gone already, or (pending) never
/// Shellglow's.
fn ufw_gone(out: &str) -> Vec<usize> {
    out.lines()
        .filter_map(|l| l.strip_prefix("shellglow-ufw rule ")?.strip_suffix(" gone")?.parse().ok())
        .collect()
}

/// What [`UFW_OPEN`] said: ufw's list, whether ufw is off, which rules (counted from 1) it found there already, and
/// what ufw said for each it added.
#[derive(Debug, Default)]
struct UfwSaid {
    status: String,
    inactive: bool,
    held: Vec<usize>,
    added: Vec<(usize, String)>,
}

impl UfwSaid {
    fn read(out: &str) -> Self {
        enum At {
            Nothing,
            Status,
            Adding(usize, String),
        }
        let mut said = Self::default();
        let mut at = At::Nothing;
        for line in out.lines() {
            let mark: Vec<&str> =
                line.strip_prefix("shellglow-ufw ").map(|m| m.split(' ').collect()).unwrap_or_default();
            let n = |w: &str| w.parse::<usize>().ok();
            match (mark.as_slice(), &mut at) {
                (["status"], _) => at = At::Status,
                (["inactive"], _) => {
                    said.inactive = true;
                    at = At::Nothing;
                }
                (["rule", w, "held"], _) if n(w).is_some() => {
                    said.held.extend(n(w));
                    at = At::Nothing;
                }
                (["rule", w, "adding"], _) if n(w).is_some() => {
                    at = At::Adding(n(w).unwrap_or_default(), String::new());
                }
                (["rule", w, "added"], At::Adding(m, text)) if n(w) == Some(*m) => {
                    said.added.push((*m, std::mem::take(text)));
                    at = At::Nothing;
                }
                (_, At::Status) => {
                    said.status.push_str(line);
                    said.status.push('\n');
                }
                (_, At::Adding(_, text)) => {
                    text.push_str(line);
                    text.push('\n');
                }
                (_, At::Nothing) => {}
            }
        }
        said
    }
}
/// Which of the rules ufw added (`Rule added`, `Rule added (v6)`), rather than found there (`Skipping adding
/// existing rule`, `Rule updated`); none when it added neither. Only one line, without IPv6: that is all of it.
fn ufw_added(out: &str) -> Option<Half> {
    let said = |what: &str| out.lines().any(|l| l.trim() == what);
    let v6_said = out.lines().any(|l| l.trim_end().ends_with("(v6)"));
    match (said("Rule added"), said("Rule added (v6)")) {
        (true, true) => Some(Half::Both),
        (true, false) if v6_said => Some(Half::V4),
        (true, false) => Some(Half::Both),
        (false, true) => Some(Half::V6),
        (false, false) => None,
    }
}
/// Which of `o`'s rules for any address `ufw status` lists with Shellglow's comment (`8080/tcp  ALLOW  Anywhere
/// # shellglow-server`, and the same with `(v6)`); none when neither. [`UFW_CLEAN`] reads it so in the shell; this
/// is the tests' measure of it.
#[cfg(test)]
fn ufw_listed(status: &str, o: &Opening) -> Option<Half> {
    let what = format!("{}/{}", o.ports(":"), o.protocol.lower());
    let comment = format!("# {UFW_COMMENT}");
    let (mut v4, mut v6) = (false, false);
    for line in status.lines().map(str::trim) {
        let Some(rule) = line.strip_suffix(&comment) else { continue };
        let words: Vec<&str> = rule.split_whitespace().collect();
        match words.as_slice() {
            [port, "ALLOW", "Anywhere"] if *port == what => v4 = true,
            [port, "(v6)", "ALLOW", "Anywhere", "(v6)"] if *port == what => v6 = true,
            _ => {}
        }
    }
    match (v4, v6) {
        (true, true) => Some(Half::Both),
        (true, false) => Some(Half::V4),
        (false, true) => Some(Half::V6),
        (false, false) => None,
    }
}
/// Whether `ufw status` says ufw is off. [`UFW_OPEN`] and [`UFW_CLEAN`] read it so in the shell; this is the
/// tests' measure of it.
#[cfg(test)]
fn ufw_inactive(status: &str) -> bool {
    status.lines().any(|l| l.trim() == "Status: inactive")
}

/// What a rule of ufw's does with what comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UfwAction {
    Allow,
    Limit,
    Deny,
    Reject,
}

impl UfwAction {
    fn of(word: &str) -> Option<Self> {
        match word {
            "ALLOW" => Some(Self::Allow),
            "LIMIT" => Some(Self::Limit),
            "DENY" => Some(Self::Deny),
            "REJECT" => Some(Self::Reject),
            _ => None,
        }
    }
    /// ALLOW and LIMIT (a few connections a minute) let other computers in.
    fn lets_in(self) -> bool {
        matches!(self, Self::Allow | Self::Limit)
    }
}

/// What a rule `ufw status` lists for `o`'s port and protocol from any address, coming in, does: one ufw would take
/// as the same rule as Shellglow's and rewrite. When its IPv4 and IPv6 rules differ, one that keeps others out
/// counts. None when there is no such rule. [`UFW_OPEN`] finds the same rules in the shell.
fn ufw_has(status: &str, o: &Opening) -> Option<UfwAction> {
    let bare = o.ports(":");
    let what = format!("{bare}/{}", o.protocol.lower());
    let actions = status.lines().filter_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let rest = match words.as_slice() {
            // `8080` without a protocol is a rule for both, which ufw reads before Shellglow's.
            [port, "(v6)", rest @ ..] | [port, rest @ ..] if *port == what || *port == bare => rest,
            _ => return None,
        };
        let (action, rest) = match rest {
            [action, "IN", rest @ ..] | [action, rest @ ..] if UfwAction::of(action).is_some() => {
                (UfwAction::of(action), rest)
            }
            _ => return None,
        };
        action.filter(|_| rest.first() == Some(&"Anywhere"))
    });
    actions.fold(None, |found, a| match found {
        Some(f) if !UfwAction::lets_in(f) => Some(f),
        _ => Some(a),
    })
}
fn ufw_enabled(conf: &str) -> bool {
    conf.lines().any(|l| {
        let l = l.trim();
        l.strip_prefix("ENABLED=").is_some_and(|v| v.trim_matches(['"', '\'']).eq_ignore_ascii_case("yes"))
    })
}

#[derive(Debug, PartialEq, Eq)]
enum NftConf {
    /// `table inet filter`, whose input chain drops what no rule lets in.
    Drops,
    /// Its input lets everything in.
    Accepts,
    /// Something else: rules Shellglow doesn't know where to add to.
    Unknown,
}

/// What the ruleset loaded at start says about the input chain.
fn nft_conf(conf: &str) -> NftConf {
    let text: String = conf
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let Some((_, after)) = text.split_once("chain input {") else {
        return if text.contains("policy drop") || text.contains("include") {
            NftConf::Unknown
        } else {
            NftConf::Accepts
        };
    };
    let input = after.split(" chain ").next().unwrap_or("");
    if !input.contains("policy drop") {
        return if text.contains("include") { NftConf::Unknown } else { NftConf::Accepts };
    }
    let table = text.split_once("chain input {").map_or("", |(before, _)| before);
    match table.rsplit_once("table ") {
        Some((_, name)) if name.starts_with("inet filter {") && input.contains("hook input") => {
            NftConf::Drops
        }
        _ => NftConf::Unknown,
    }
}

/// The files an nftables ruleset includes: the path when it is a plain absolute one, none when it isn't (a
/// pattern such as `/etc/nftables.d/*.nft`, or a relative path).
fn nft_includes(conf: &str) -> Vec<Option<String>> {
    conf.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| l.strip_prefix("include"))
        .filter(|rest| rest.starts_with([' ', '\t', '"']))
        .map(|rest| {
            let path = rest.trim().trim_matches('"');
            let plain = path.starts_with('/') && !path.contains(['*', '?', '[', '"']);
            plain.then(|| path.to_string())
        })
        .collect()
}

/// Shellglow's chain, holding exactly `open`; made, and jumped to from the input chain, the first time.
fn nft_batch(open: &[Opening], jump: Option<u64>) -> String {
    let mut s = String::new();
    if jump.is_none() {
        s.push_str(&format!("add chain inet filter {NFT_CHAIN}\n"));
    }
    s.push_str(&format!("flush chain inet filter {NFT_CHAIN}\n"));
    for o in open {
        s.push_str(&format!(
            "add rule inet filter {NFT_CHAIN} {} dport {} accept\n",
            o.protocol.lower(),
            o.ports("-")
        ));
    }
    if jump.is_none() {
        s.push_str(&format!("insert rule inet filter input jump {NFT_CHAIN}\n"));
    }
    s
}

/// Take Shellglow's chain away. All or nothing: when the chain isn't there, the handle may be another rule's now,
/// and nothing is deleted.
fn nft_close_batch(jump: u64) -> String {
    format!(
        "flush chain inet filter {NFT_CHAIN}\ndelete rule inet filter input handle {jump}\ndelete chain inet filter \
         {NFT_CHAIN}\n"
    )
}

/// Run by the administrator's shell as `sh -c NFT_RESET shellglow-nft <nft> <close|open>`. Lists the input chain
/// with handles, deletes every rule there that jumps to Shellglow's chain, then the chain; with `open`, loads the
/// batch on its standard input. It fails when any of that can't be done, so a failure never passes for "nothing
/// is open". Fixed text: nothing anyone typed, and no path, is part of it.
const NFT_RESET: &str = r#"nft="$1"
rules=$("$nft" -a list chain inet filter input 2>/dev/null)
printf '%s\n' "$rules" | while read -r line; do
  case "$line" in
    *'jump shellglow_servers # handle '*)
      handle=${line##* }
      case "$handle" in ''|*[!0-9]*) exit 1 ;; esac
      "$nft" delete rule inet filter input handle "$handle" || exit 1 ;;
  esac
done || exit 1
if "$nft" list chain inet filter shellglow_servers >/dev/null 2>&1; then
  "$nft" flush chain inet filter shellglow_servers || exit 1
  "$nft" delete chain inet filter shellglow_servers || exit 1
fi
[ "$2" = open ] || exit 0
exec "$nft" -e -a -f -
"#;

/// The handle nft gave the jump to Shellglow's chain (`... jump shellglow_servers # handle 27`).
fn nft_handle(out: &str) -> Option<u64> {
    let line = out.lines().find(|l| l.contains(&format!("jump {NFT_CHAIN}")))?;
    line.rsplit_once("# handle ")?.1.trim().parse().ok()
}

// ---- Windows scripts ----

/// Where the program's path reaches the check, never as part of the script's own text.
const PROGRAM_VAR: &str = "SHELLGLOW_FIREWALL_PROGRAM";
/// Where Windows' own PowerShell is, for the script that asks for an administrator's yes.
const POWERSHELL_VAR: &str = "SHELLGLOW_POWERSHELL";

/// UTF-16 text as base64: the form PowerShell takes without reading any of it as its own syntax.
fn encoded(text: &str) -> String {
    use base64::Engine;
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(wide)
}

/// The rules for the program whose path `source` gives, kept in `$mine`; the path is kept in `$p`. `store`:
/// ActiveStore for what Windows does (its own rules and those set by an administrator's policy), read-only;
/// PersistentStore for the rules on this computer that can be changed.
fn rules_of(source: &str, store: &str) -> String {
    format!(
        "$p = {source}; $mine = @(Get-NetFirewallApplicationFilter -PolicyStore {store} | Where-Object {{ \
         [Environment]::ExpandEnvironmentVariables($_.Program) -ieq $p }} | Get-NetFirewallRule | \
         Where-Object {{ $_.Enabled -eq 'True' -and $_.Direction -eq 'Inbound' }}); $g = '{GROUP}';"
    )
}

/// The administrator's script has an environment of its own, so the path comes as base64, which can't hold a
/// quote, decoded by the script.
fn decoded_path(program: &Path) -> String {
    format!(
        "[Text.Encoding]::Unicode.GetString([Convert]::FromBase64String('{}'))",
        encoded(&program.to_string_lossy())
    )
}

/// The rule that keeps other computers out of this program on Public networks while a server runs. Without it, a
/// computer on a Public network as well as a Private one gets Windows' own question when a server listens, and its
/// "Allow" there lets in every port of the program, for good.
fn public_block() -> String {
    format!("{GROUP}: Public networks")
}

/// `'name','name'`, and the Public networks' rule when `public`: rule names are fixed words and numbers alone.
fn names_of(list: &[Opening], public: bool) -> String {
    let public = public.then(public_block);
    list.iter().map(Opening::rule_name).chain(public).map(|n| format!("'{n}'")).collect::<Vec<_>>().join(",")
}

/// The internal name of each rule Windows' own question makes, the same in every language: the rest is an id and
/// the program's path. A rule made by hand has an id alone, or the name it was given.
const ASKED: &str = r"^(TCP|UDP) Query User\{";

/// Find the rules that would win over Shellglow's own for `new`: those that block this program on private and
/// work networks, for a protocol and port being opened, from any address (Windows makes such when its own question
/// is answered "Cancel"). They are kept in `$gone` for [`UNBLOCK`]. Any other blocking rule over these ports stays
/// as it is, kept in `$kept`: one for only some addresses, and one that also covers ports that aren't being opened
/// (a rule of the person's own: taking it away, or narrowing it, would let in more than was asked for). A rule for
/// every port covers others too, so it goes only when Windows' own question made it ([`ASKED`]). Only reads:
/// nothing is changed before everything has been read.
fn find_blocks(new: &[Opening]) -> String {
    format!(
        "$want = @({}); {OVERLAPS} \
         $more = {{ param($f, $r) foreach ($l in @($f.LocalPort)) {{ if ([string]$l -eq 'Any') {{ \
         if ([string]$r.Name -match '{ASKED}') {{ continue }}; return $true }}; \
         $e = ([string]$l).Split('-'); $in = $false; foreach ($w in $want) {{ \
         if (@($w.t, $w.n) -contains [string]$f.Protocol -and $e[0] -match '^[0-9]+$' -and [int]$e[0] -ge $w.a \
         -and [int]$e[-1] -le $w.b) {{ $in = $true }} }}; if (-not $in) {{ return $true }} }}; return $false }}; \
         $blocks = @($mine | Where-Object {{ $_.Action -eq 'Block' -and [string]$_.Profile -match \
         'Any|Private|Domain' }} | ForEach-Object {{ $f = $_ | Get-NetFirewallPortFilter; \
         if (& $overlaps $f) {{ [pscustomobject]@{{ r = $_; wins = \
         ([string]($_ | Get-NetFirewallAddressFilter).RemoteAddress -eq 'Any') -and -not (& $more $f $_) }} }} }}); \
         $gone = @($blocks | Where-Object {{ $_.wins }} | ForEach-Object {{ $_.r }}); \
         $kept = @($blocks | Where-Object {{ -not $_.wins }});",
        wanted_list(new)
    )
}

/// The openings as a PowerShell list's items: fixed words and numbers alone.
fn wanted_list(list: &[Opening]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|o| {
            let (name, number) = (o.protocol.name(), o.protocol.number());
            format!("@{{ t = '{name}'; n = '{number}'; a = {}; b = {} }}", o.first, o.last)
        })
        .collect();
    items.join(",")
}

/// `$overlaps`: whether a rule's port filter takes in any port of any of the openings in `$want`.
const OVERLAPS: &str = "$overlaps = { param($f) foreach ($w in $want) { \
     if (@('Any', $w.t, $w.n) -notcontains [string]$f.Protocol) { continue }; \
     foreach ($l in @($f.LocalPort)) { $e = ([string]$l).Split('-'); if ([string]$l -eq 'Any' -or \
     ($e[0] -match '^[0-9]+$' -and [int]$e[0] -le $w.b -and [int]$e[-1] -ge $w.a)) { return $true } } }; \
     return $false };";

/// Say, after `shellglow-blocked`, the places in `list` that a blocking rule of this program on private or work
/// networks takes in. Read from what Windows does (the ActiveStore), which needs no administrator. A reading that
/// fails ends the script, so it is never taken as "nothing blocks". The path comes from the environment.
fn blocked_script(list: &[Opening]) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'; {} $all = @({}); {OVERLAPS} \
         $blocks = @($mine | Where-Object {{ $_.Action -eq 'Block' -and [string]$_.Profile -match \
         'Any|Private|Domain' }} | ForEach-Object {{ $_ | Get-NetFirewallPortFilter }}); \
         $hit = @(for ($i = 0; $i -lt $all.Count; $i++) {{ $want = @($all[$i]); \
         if (@($blocks | Where-Object {{ & $overlaps $_ }}).Count -gt 0) {{ $i }} }}); \
         \"shellglow-blocked $hit\"",
        rules_of(&format!("$env:{PROGRAM_VAR}"), "ActiveStore"),
        wanted_list(list)
    )
}

/// Take away what [`find_blocks`] found would win (`$gone`). One that also covered Public is narrowed to Public,
/// so it still blocks there what it blocked, and no more. A blocking rule set by an administrator's policy can't
/// be taken away from here.
const UNBLOCK: &str = " $gone | Where-Object { [string]$_.Profile -match 'Any|Public' } | \
     Set-NetFirewallRule -Profile Public; \
     $gone | Where-Object { [string]$_.Profile -notmatch 'Any|Public' } | Remove-NetFirewallRule;";

/// Ends the administrator's script with 3 when a block of the person's own was left over these ports, which keeps
/// some or all computers out of a port just let in.
const EXIT_IF_KEPT: &str = " if (@($kept).Count -gt 0) { exit 3 };";

/// Find whether the Public networks' rule is there and does what it is for, kept in `$guarded`: a rule of that
/// name in the group counts only when it blocks everything of this program on Public networks (every protocol,
/// port, address, interface, service and kind of connection). Its name alone proves nothing: one an administrator
/// narrowed (to TCP, say) would leave the rest to whatever else allows it. Only reads.
fn find_public() -> String {
    format!(
        "$whole = {{ param($r) $f = $r | Get-NetFirewallPortFilter; $a = $r | Get-NetFirewallAddressFilter; \
         $i = $r | Get-NetFirewallInterfaceTypeFilter; $n = $r | Get-NetFirewallInterfaceFilter; \
         $v = $r | Get-NetFirewallServiceFilter; $s = $r | Get-NetFirewallSecurityFilter; \
         ([string]$f.Protocol -eq 'Any') -and ([string]$f.LocalPort -eq 'Any') -and \
         ([string]$f.RemotePort -eq 'Any') -and ([string]$a.LocalAddress -eq 'Any') -and \
         ([string]$a.RemoteAddress -eq 'Any') -and ([string]$i.InterfaceType -eq 'Any') -and \
         ([string]$n.InterfaceAlias -eq 'Any') -and ([string]$v.Service -eq 'Any') -and \
         ([string]$s.Authentication -eq 'NotRequired') -and ([string]$s.Encryption -eq 'NotRequired') -and \
         ([string]$s.LocalUser -eq 'Any') -and ([string]$s.RemoteUser -eq 'Any') -and \
         ([string]$s.RemoteMachine -eq 'Any') }}; \
         $guarded = @($mine | Where-Object {{ $_.Group -eq $g -and $_.DisplayName -eq '{}' -and \
         $_.Action -eq 'Block' -and [string]$_.Profile -match 'Any|Public' -and (& $whole $_) }}).Count -gt 0;",
        public_block()
    )
}

/// Make the Public networks' rule unless [`find_public`] found it whole. A server started while another runs
/// never takes it away to make it again: if the script stopped in between, the one already listening would be left
/// without it. One that is there but narrowed stays too, with a whole one made beside it.
fn keep_public() -> String {
    format!(
        " if (-not $guarded) {{ New-NetFirewallRule -DisplayName '{}' -Group $g -Direction Inbound -Action Block \
         -Program $p -Profile Public | Out-Null }};",
        public_block()
    )
}

/// Let in exactly these ports and protocols, for this program, on private and work networks. A rule of the same
/// name there from before is replaced, never doubled. Everything is read first ([`find_public`], [`find_blocks`]),
/// so a reading that fails ends the script before anything was changed. Then the Public networks' rule comes
/// first, and one there already stays ([`keep_public`]).
fn open_script(program: &Path, new: &[Opening]) -> String {
    let mut s = format!(
        "$ErrorActionPreference = 'Stop'; {} {} {}{}{UNBLOCK} @($mine | Where-Object {{ $_.Group -eq $g -and \
         $_.DisplayName -in @({}) }}) | Remove-NetFirewallRule;",
        rules_of(&decoded_path(program), "PersistentStore"),
        find_public(),
        find_blocks(new),
        keep_public(),
        names_of(new, false)
    );
    for o in new {
        s.push_str(&format!(
            " New-NetFirewallRule -DisplayName '{}' -Group $g -Direction Inbound -Action Allow -Program $p \
             -Protocol {} -LocalPort {} -Profile Private,Domain | Out-Null;",
            o.rule_name(),
            o.protocol.name(),
            o.ports("-")
        ));
    }
    s.push_str(EXIT_IF_KEPT);
    s
}

/// Take away Shellglow's rules for these ports, with the Public networks' one when `public` (the last server is
/// closing), or (`None`) every rule of its group for this program.
fn close_script(program: &Path, only: Option<&[Opening]>, public: bool) -> String {
    let which =
        only.map_or(String::new(), |list| format!(" -and $_.DisplayName -in @({})", names_of(list, public)));
    format!(
        "$ErrorActionPreference = 'Stop'; {} @($mine | Where-Object {{ $_.Group -eq $g{which} }}) | \
         Remove-NetFirewallRule",
        rules_of(&decoded_path(program), "PersistentStore")
    )
}

/// A rule that lets other computers reach every port of this program (any port, outside Shellglow's group).
const WIDE: &str = "$_.Action -eq 'Allow' -and $_.Group -ne $g -and @($_ | Get-NetFirewallPortFilter | \
     Where-Object { [string]$_.LocalPort -eq 'Any' }).Count -gt 0";

/// Take away the rules that let other computers reach every port of this program.
fn wide_script(program: &Path) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'; {} @($mine | Where-Object {{ {WIDE} }}) | Remove-NetFirewallRule",
        rules_of(&decoded_path(program), "PersistentStore")
    )
}

/// Reads the path from the environment the check is started with. Says how many Public networks the computer is
/// on and how many others, how many rules let other computers reach every port of this program (and can be taken
/// away), how many rules from the organisation block it on the networks that aren't Public, and on how many
/// networks the organisation ignores rules made on this computer.
fn check_script() -> String {
    format!(
        "{} $cats = @(Get-NetConnectionProfile | ForEach-Object {{ $c = [string]$_.NetworkCategory; \
         if ($c -eq 'DomainAuthenticated') {{ 'Domain' }} else {{ $c }} }}); \
         $others = @($cats | Where-Object {{ $_ -ne 'Public' }}); \
         $public = @($cats | Where-Object {{ $_ -eq 'Public' }}); \
         $covers = {{ param($r, $on) $f = [string]$r.Profile; if ($on.Count -eq 0) {{ return $false }}; \
         if ($f -eq 'Any') {{ return $true }}; foreach ($c in $on) {{ if ($f -match $c) {{ return $true }} }}; \
         return $false }}; \
         $wide = @($mine | Where-Object {{ [string]$_.PolicyStoreSourceType -eq 'Local' -and {WIDE} }}).Count; \
         $held = @($mine | Where-Object {{ $_.Action -eq 'Block' -and [string]$_.PolicyStoreSourceType -ne 'Local' \
         -and (& $covers $_ $others) }}).Count; \
         $ignored = @(Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object {{ \
         [string]$_.AllowLocalFirewallRules -eq 'False' }}).Count; \
         \"shellglow $($public.Count) $($others.Count) $wide $held $ignored\"",
        rules_of(&format!("$env:{PROGRAM_VAR}"), "ActiveStore")
    )
}

/// Asks for an administrator's yes, then runs `inner` with it. It ends with 0 when `inner` did, with 2 when the
/// question was answered No (Windows' "cancelled", 1223), and with 1 for anything else.
fn elevate_script(inner: &str) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'; \
         try {{ $p = Start-Process -FilePath $env:{POWERSHELL_VAR} -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
         -ArgumentList '-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-EncodedCommand','{}' }} \
         catch {{ $c = $_.Exception; while ($c) {{ if ($c.NativeErrorCode -eq 1223) {{ exit 2 }}; \
         $c = $c.InnerException }}; exit 1 }}; \
         if ($p -and $p.ExitCode -eq 3) {{ exit 3 }}; if (-not $p -or $p.ExitCode -ne 0) {{ exit 1 }}; exit 0",
        encoded(inner)
    )
}

fn windows_outcome(ran: std::io::Result<Ran>) -> Result<(), Trouble> {
    match ran.map(|r| r.code) {
        Ok(Some(0)) => Ok(()),
        Ok(Some(2)) => Err(Trouble::SaidNo),
        _ => Err(Trouble::Failed),
    }
}

/// Windows' own PowerShell, by its full path: never one found in the current folder or on the PATH.
fn powershell_path() -> PathBuf {
    crate::session::local::system32(r"WindowsPowerShell\v1.0\powershell.exe")
}

/// PowerShell, ready to run `script` about `program`, with no console window.
fn powershell(script: &str, program: &Path) -> Command {
    let mut c = Command::new(powershell_path());
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
        &encoded(script),
    ])
    .env(PROGRAM_VAR, program)
    .env(POWERSHELL_VAR, powershell_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Read what the check says.
fn read(answer: &str) -> Option<Reading> {
    let line = answer.lines().find_map(|l| l.trim().strip_prefix("shellglow "))?;
    let n: Vec<u32> = line.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    let [public, others, wide, held, ignored] = n.as_slice() else { return None };
    // On a Private or work network, that is where other computers come from: a Public link beside it (a direct
    // cable to a storage box) isn't.
    Some(Reading {
        public_only: *public > 0 && *others == 0,
        wide: *wide,
        organisation: *held > 0 || *ignored > 0,
    })
}

#[cfg(test)]
mod tests;
