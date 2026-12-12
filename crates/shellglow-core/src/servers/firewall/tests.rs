// SPDX-License-Identifier: GPL-3.0-only
//! Nothing here touches this computer's firewall: every command goes to a fake runner, which says what it was told.

use super::*;
const KEPT_ENDS_WITH_3: &str = " if (@($kept).Count -gt 0) { exit 3 };";
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug)]
struct Call {
    program: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    input: Option<String>,
    /// Whether the watched file (the ledger) was there while it ran.
    watched: bool,
    /// What the watched file said while it ran.
    seen: Option<String>,
}

/// Answers each run in turn (then: done, nothing said), and keeps what it was asked to run.
#[derive(Default)]
struct Fake {
    answers: Mutex<VecDeque<std::io::Result<Ran>>>,
    calls: Mutex<Vec<Call>>,
    files: HashMap<PathBuf, String>,
    /// Files that are there but can't be read.
    broken: Vec<PathBuf>,
    present: Vec<PathBuf>,
    watch: Mutex<Option<PathBuf>>,
}

impl Fake {
    fn with(present: &[&str], files: &[(&str, &str)]) -> Self {
        Self {
            present: present.iter().map(PathBuf::from).collect(),
            files: files.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_string())).collect(),
            ..Self::default()
        }
    }
    fn answer(&self, a: std::io::Result<Ran>) {
        self.answers.lock().unwrap().push_back(a);
    }
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
    fn forget_calls(&self) {
        self.calls.lock().unwrap().clear();
    }
}

impl Runner for Fake {
    fn run(&self, command: Command, input: Option<&str>) -> std::io::Result<Ran> {
        let watch = self.watch.lock().unwrap().clone();
        let watched = watch.as_ref().is_some_and(|p| p.exists());
        let seen = watch.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
        self.calls.lock().unwrap().push(Call {
            program: command.get_program().to_string_lossy().into_owned(),
            args: command.get_args().map(|a| a.to_string_lossy().into_owned()).collect(),
            env: command
                .get_envs()
                .filter_map(|(k, v)| {
                    Some((k.to_string_lossy().into_owned(), v?.to_string_lossy().into_owned()))
                })
                .collect(),
            input: input.map(str::to_string),
            watched,
            seen,
        });
        self.answers.lock().unwrap().pop_front().unwrap_or_else(|| Ok(said(0, "", "")))
    }
    fn read(&self, path: &Path) -> std::io::Result<String> {
        if self.broken.iter().any(|p| p == path) {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        self.files.get(path).cloned().ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }
    fn exists(&self, path: &Path) -> bool {
        self.present.iter().any(|p| p == path)
    }
}

fn said(code: i32, out: &str, err: &str) -> Ran {
    Ran { code: Some(code), out: out.into(), err: err.into() }
}

fn ledger_path() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("shellglow-firewall-{}", crate::model::new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("firewall-openings.txt")
}

fn keeper(os: Os, fake: &Arc<Fake>) -> (Keeper, PathBuf) {
    let ledger = ledger_path();
    (Keeper::new(fake.clone(), os, PathBuf::from(r"C:\Apps\shellglow.exe"), ledger.clone()), ledger)
}

impl Keeper {
    /// A start asked for now, in the stretch of time that is current: what it reaches. Its lease stays with the
    /// keeper until [`Keeper::close`] gives back every lease of its kind.
    fn open_for(&self, kind: ServerKind, port: u16) -> Result<Reach, Trouble> {
        match self.open(kind, port, self.epoch()) {
            Ok(opened) => Ok(opened.reach),
            Err(Refused::Trouble(t)) => Err(t),
            Err(Refused::TurnedAway) => panic!("turned away"),
        }
    }
    /// How many rules the keeper knows of in the firewall, claimed or not.
    fn known(&self) -> usize {
        self.state().rules.len()
    }
    /// The same, for the lease.
    fn lease(&self, kind: ServerKind, port: u16) -> Lease {
        self.open(kind, port, self.epoch()).unwrap().lease
    }
    /// The servers of these kinds have stopped: every lease of theirs is given back, with one question.
    fn close(&self, kinds: &[ServerKind]) -> Result<(), Trouble> {
        let leases: Vec<Lease> = {
            let st = self.state();
            st.leases.iter().filter(|(_, c)| kinds.contains(&c.kind)).map(|(id, _)| Lease(*id)).collect()
        };
        self.release(&leases)
    }
}

/// The text PowerShell is given, decoded back.
fn decode(b64: &str) -> String {
    use base64::Engine;
    let wide = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
    let units: Vec<u16> = wide.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16(&units).unwrap()
}
fn script_of(c: &Call) -> String {
    let at = c.args.iter().position(|a| a == "-EncodedCommand").unwrap();
    decode(&c.args[at + 1])
}
/// The administrator's script inside the script that asks for the administrator's yes.
fn inner_of(c: &Call) -> String {
    let outer = script_of(c);
    let start = outer.find("'-EncodedCommand','").unwrap() + "'-EncodedCommand','".len();
    let end = start + outer[start..].find('\'').unwrap();
    decode(&outer[start..end])
}

// ---- What each server needs ----

#[test]
fn each_server_needs_exactly_its_own_port_and_protocol() {
    let o = openings(ServerKind::Http, 8080);
    assert_eq!(o, vec![Opening { kind: ServerKind::Http, protocol: Protocol::Tcp, first: 8080, last: 8080 }]);
    assert_eq!(o[0].rule_name(), "Shellglow servers: HTTP TCP 8080");
    assert_eq!(o[0].words(), "TCP 8080");
    let dns = openings(ServerKind::Dns, 53);
    assert_eq!((dns.len(), dns[0].protocol, dns[0].first), (1, Protocol::Udp, 53));
    for k in [ServerKind::Tftp, ServerKind::Dhcp, ServerKind::Ntp, ServerKind::Syslog] {
        assert_eq!(openings(k, 1000)[0].protocol, Protocol::Udp, "{k:?}");
    }
    for k in [ServerKind::Ssh, ServerKind::Telnet, ServerKind::Iperf] {
        assert_eq!(openings(k, 1000)[0].protocol, Protocol::Tcp, "{k:?}");
    }
    // FTP sends files on its fixed range.
    let ftp = openings(ServerKind::Ftp, 21);
    assert_eq!(ftp.len(), 2);
    assert_eq!((ftp[1].first, ftp[1].last), crate::servers::FTP_PASSIVE);
    assert_eq!(ftp[1].rule_name(), "Shellglow servers: FTP TCP 50100-50199");
    // Nothing to open for the scheduler, or for a port the system picks.
    assert!(openings(ServerKind::Cron, 0).is_empty() && openings(ServerKind::Http, 0).is_empty());
}

#[test]
fn rule_names_are_fixed_words_and_numbers_only() {
    for k in ServerKind::ALL {
        for o in openings(k, 65535) {
            let name = o.rule_name();
            assert!(name.starts_with(GROUP), "{name}");
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || " :-".contains(c)), "{name}");
        }
    }
}

// ---- Windows ----

#[test]
fn the_windows_rule_is_for_this_program_this_port_and_private_networks() {
    let s = open_script(Path::new(r"C:\x.exe"), &openings(ServerKind::Ftp, 21));
    assert!(s.starts_with("$ErrorActionPreference = 'Stop';"), "{s}");
    for port in ["21", "50100-50199"] {
        let rule = format!(
            "New-NetFirewallRule -DisplayName 'Shellglow servers: FTP TCP {port}' -Group $g -Direction Inbound \
             -Action Allow -Program $p -Protocol TCP -LocalPort {port} -Profile Private,Domain | Out-Null;"
        );
        assert!(s.contains(&rule), "{s}");
    }
    // Never a rule for every port: each allowing rule names its port.
    assert_eq!(s.matches("-Action Allow").count(), s.matches("-LocalPort ").count());
    assert_eq!(s.matches("-Action Allow").count(), 2);
    // Rules of the same name go first, so asking twice doesn't double them.
    assert!(s.contains(
        "@($mine | Where-Object { $_.Group -eq $g -and $_.DisplayName -in @('Shellglow servers: FTP TCP 21',\
         'Shellglow servers: FTP TCP 50100-50199') }) | Remove-NetFirewallRule;"
    ));
    // Public networks stay closed while it runs, so Windows' own question (whose "Allow" opens every port) never
    // comes on a computer that is on a Public network too. The rule is made when it isn't there whole, before
    // anything else changes, and never taken away to be made again: another server may be listening behind it.
    assert!(s.contains(
        " if (-not $guarded) { New-NetFirewallRule -DisplayName 'Shellglow servers: Public networks' -Group $g \
         -Direction Inbound -Action Block -Program $p -Profile Public | Out-Null };"
    ));
    assert_eq!(s.matches("-Action Block").count(), 1, "{s}");
    assert!(s.find("-Action Block") < s.find("Remove-NetFirewallRule"), "{s}");
    assert!(s.contains("$g = 'Shellglow servers';") && s.contains("-PolicyStore PersistentStore"), "{s}");
    // Blocking rules on private networks would win over it; one that covered Public still blocks there, as
    // the rule it was: never a new one, which would block every port of the program for good.
    assert!(
        s.contains("-match 'Any|Private|Domain'") && s.contains("| Set-NetFirewallRule -Profile Public;")
    );
    assert!(!s.contains("-DisplayName 'Shellglow' "), "{s}");
}

/// The whole administrator's script, run by Windows' own PowerShell on made-up rules (the firewall's commands are
/// replaced by functions of the same names, so this computer's rules are never read or changed): what it says it
/// did, in order.
#[cfg(windows)]
fn opening_over(rules: &[&str]) -> Vec<String> {
    let program = Path::new(r"C:\x.exe");
    let script = format!(
        "function Fake-Rule($n, $a, $on, $proto = 'Any', $alias = 'Any', $service = 'Any', $user = 'Any') {{ \
         [pscustomobject]@{{ DisplayName = $n; Alias = $alias; Service = $service; User = $user; \
         Group = 'Shellglow servers'; \
         Enabled = 'True'; Direction = 'Inbound'; Action = $a; Profile = $on; \
         Ports = [pscustomobject]@{{ Protocol = $proto; LocalPort = 'Any'; RemotePort = 'Any' }}; \
         Addresses = [pscustomobject]@{{ LocalAddress = 'Any'; RemoteAddress = 'Any' }} }} }}; \
         $rules = @({}); \
         function Get-NetFirewallApplicationFilter {{ $rules | ForEach-Object {{ [pscustomobject]@{{ \
         Program = 'C:\\x.exe'; Rule = $_ }} }} }}; \
         function Get-NetFirewallRule {{ process {{ $_.Rule }} }}; \
         function Get-NetFirewallPortFilter {{ process {{ $_.Ports }} }}; \
         function Get-NetFirewallAddressFilter {{ process {{ $_.Addresses }} }}; \
         function Get-NetFirewallInterfaceTypeFilter {{ process {{ [pscustomobject]@{{ InterfaceType = 'Any' }} }} }}; \
         function Get-NetFirewallInterfaceFilter {{ process {{ [pscustomobject]@{{ InterfaceAlias = $_.Alias }} }} }}; \
         function Get-NetFirewallServiceFilter {{ process {{ [pscustomobject]@{{ Service = $_.Service }} }} }}; \
         function Get-NetFirewallSecurityFilter {{ process {{ [pscustomobject]@{{ Authentication = 'NotRequired'; \
         Encryption = 'NotRequired'; LocalUser = 'Any'; RemoteUser = $_.User; RemoteMachine = 'Any' }} }} }}; \
         function Remove-NetFirewallRule {{ process {{ [Console]::WriteLine(\"removed $($_.DisplayName)\") }} }}; \
         function Set-NetFirewallRule {{ process {{ [Console]::WriteLine(\"set $($_.DisplayName)\") }} }}; \
         function New-NetFirewallRule {{ param($DisplayName) [Console]::WriteLine(\"new $DisplayName\") }}; {}",
        rules.join(","),
        open_script(program, &openings(ServerKind::Http, 8080))
    );
    let out = powershell(&script, program).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(windows)]
#[test]
fn the_public_networks_rule_is_kept_across_starts_and_made_only_when_missing() {
    // The first server: the Public networks' rule is made before anything else.
    assert_eq!(
        opening_over(&[]),
        ["new Shellglow servers: Public networks", "new Shellglow servers: HTTP TCP 8080"]
    );
    // Another server runs: its Public networks' rule is never taken away, so nothing that goes wrong later in the
    // script can leave that server without it. Only the rule being opened again is replaced.
    let running = [
        "(Fake-Rule 'Shellglow servers: Public networks' 'Block' 'Public')",
        "(Fake-Rule 'Shellglow servers: TFTP UDP 69' 'Allow' 'Private, Domain')",
        "(Fake-Rule 'Shellglow servers: HTTP TCP 8080' 'Allow' 'Private, Domain')",
    ];
    assert_eq!(
        opening_over(&running),
        ["removed Shellglow servers: HTTP TCP 8080", "new Shellglow servers: HTTP TCP 8080"]
    );
    // A rule of that name that no longer blocks Public networks doesn't count as one.
    let allowing = ["(Fake-Rule 'Shellglow servers: Public networks' 'Allow' 'Public')"];
    assert_eq!(
        opening_over(&allowing).first().map(String::as_str),
        Some("new Shellglow servers: Public networks")
    );
    // Nor does one that blocks only part of what reaches the program (narrowed to TCP by an administrator, say):
    // a UDP server behind it would be left to whatever else allows it on Public networks. A whole one is made
    // beside it, and the narrowed one is never taken away first. The same for one network card, one Windows
    // service or some users.
    for only in
        ["'TCP'", "'Any' 'Ethernet'", "'Any' 'Any' 'Spooler'", "'Any' 'Any' 'Any' 'O:LSD:(A;;CC;;;WD)'"]
    {
        let narrowed = format!("(Fake-Rule 'Shellglow servers: Public networks' 'Block' 'Public' {only})");
        assert_eq!(
            opening_over(&[narrowed.as_str()]),
            ["new Shellglow servers: Public networks", "new Shellglow servers: HTTP TCP 8080"],
            "{only}"
        );
    }
}

/// The part that takes away blocking rules, run by Windows' own PowerShell on made-up rules: the firewall's
/// commands are replaced by functions of the same names, so this computer's rules are never read or changed.
#[cfg(windows)]
#[test]
fn only_blocking_rules_that_would_win_are_taken_away() {
    let mut script = String::from(
        "$ErrorActionPreference = 'Stop'; \
         function Get-NetFirewallPortFilter { process { $_.Ports } }; \
         function Get-NetFirewallAddressFilter { process { $_.Addresses } }; \
         function Remove-NetFirewallRule { process { \"removed $($_.Name)\" } }; \
         function Set-NetFirewallRule { param([Parameter(ValueFromPipeline)]$r, $Profile) \
         process { \"set $($r.Name) $Profile\" } }; \
         function New-NetFirewallRule { 'new' }; \
         function Fake-Rule($n, $a, $on, $proto, $port, $from) { [pscustomobject]@{ Name = $n; Action = $a; \
         Profile = $on; Ports = [pscustomobject]@{ Protocol = $proto; LocalPort = $port }; \
         Addresses = [pscustomobject]@{ RemoteAddress = $from } } }; $mine = @(",
    );
    let rules = [
        // What Windows' own "Cancel" leaves.
        "(Fake-Rule 'TCP Query User{1-2}C:\\x.exe' 'Block' 'Private' 'TCP' 'Any' 'Any')",
        "(Fake-Rule 'TCP Query User{3-4}C:\\x.exe' 'Block' 'Private, Public' 'TCP' 'Any' 'Any')",
        // The same made by the person, who wants nobody in: it keeps out of every other port as well.
        "(Fake-Rule '{0f-5e}' 'Block' 'Private' 'TCP' 'Any' 'Any')",
        "(Fake-Rule 'everything' 'Block' 'Private, Public' 'Any' 'Any' 'Any')",
        "(Fake-Rule 'any-profile' 'Block' 'Any' 'TCP' '21' 'Any')",
        "(Fake-Rule 'in-range' 'Block' 'Domain' 'TCP' '50150-50160' 'Any')",
        // A rule of the person's own that also blocks ports no server asked for: taking it away, or narrowing it
        // to Public, would let in what it kept out there (TCP 80 here). It stays whole.
        "(Fake-Rule 'and-more' 'Block' 'Domain' 'TCP' @('80','50150-50300') 'Any')",
        "(Fake-Rule 'and-more-public' 'Block' 'Any' 'TCP' @('21','8443') 'Any')",
        // The protocol by its number, as text or as a number: 6 is TCP.
        "(Fake-Rule 'numbered' 'Block' 'Private' '6' '21' 'Any')",
        "(Fake-Rule 'numbered-wide' 'Block' 'Private, Public' 6 'Any' 'Any')",
        "(Fake-Rule 'numbered-udp' 'Block' 'Private' '17' 'Any' 'Any')",
        // None of these keeps anyone from the ports being opened.
        "(Fake-Rule 'other-protocol' 'Block' 'Private' 'UDP' 'Any' 'Any')",
        "(Fake-Rule 'other-port' 'Block' 'Private' 'TCP' '8080' 'Any')",
        "(Fake-Rule 'one-address' 'Block' 'Private' 'TCP' 'Any' '10.0.0.9')",
        "(Fake-Rule 'public-only' 'Block' 'Public' 'Any' 'Any' 'Any')",
        "(Fake-Rule 'allowing' 'Allow' 'Private' 'TCP' '21' 'Any')",
    ];
    script.push_str(&rules.join(","));
    script.push_str("); ");
    script.push_str(&find_blocks(&openings(ServerKind::Ftp, 21)));
    script.push_str(UNBLOCK);
    script.push_str(KEPT_ENDS_WITH_3);
    let out = powershell(&script, Path::new(r"C:\x.exe")).output().unwrap();
    // A block for one address stays, and one that names other ports too: some computers are kept out, which the
    // caller is told by the code 3.
    assert_eq!(out.status.code(), Some(3), "{}", String::from_utf8_lossy(&out.stderr));
    let said = String::from_utf8_lossy(&out.stdout);
    let mut said: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    said.sort_unstable();
    assert_eq!(
        said,
        [
            "removed TCP Query User{1-2}C:\\x.exe",
            "removed in-range",
            "removed numbered",
            "set TCP Query User{3-4}C:\\x.exe Public",
            "set any-profile Public"
        ]
    );
}

#[test]
fn a_block_for_some_addresses_is_kept_and_told_to_the_caller() {
    // Held as Shellglow's own, so stopping the server must ask to close it.
    let held = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &held);
    held.answer(Ok(said(3, "", "")));
    k.open_for(ServerKind::Http, 8080).unwrap();
    assert!(k.holds(ServerKind::Http) && !k.holds(ServerKind::Ftp));
    let s = open_script(Path::new(r"C:\x.exe"), &openings(ServerKind::Http, 8080));
    assert!(s.ends_with(KEPT_ENDS_WITH_3), "{s}");
    assert!(elevate_script("x").contains("if ($p -and $p.ExitCode -eq 3) { exit 3 };"));
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    fake.answer(Ok(said(3, "", "")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Blocked));
    assert!(k.is_blocked(ServerKind::Http) && !k.is_open(ServerKind::Http));
    // Still Shellglow's own rule: stopping the server takes it away.
    fake.forget_calls();
    assert_eq!(k.close(&[ServerKind::Http]), Ok(()));
    assert_eq!(fake.calls().len(), 1);
    assert!(!k.is_blocked(ServerKind::Http));
}

#[test]
fn closing_takes_away_only_shellglow_s_rules_for_this_program() {
    let p = Path::new(r"C:\x.exe");
    let s = close_script(p, Some(&openings(ServerKind::Http, 8080)), false);
    assert!(s.ends_with(
        "@($mine | Where-Object { $_.Group -eq $g -and $_.DisplayName -in @('Shellglow servers: HTTP TCP 8080') }) | \
         Remove-NetFirewallRule"
    ));
    // Leftovers: every rule of the group, still only this program's.
    let all = close_script(p, None, false);
    assert!(all.ends_with("@($mine | Where-Object { $_.Group -eq $g }) | Remove-NetFirewallRule"), "{all}");
    assert!(all.contains("ExpandEnvironmentVariables($_.Program) -ieq $p"));
    // The old rule for every port: an allowing one outside the group, on any port.
    let wide = wide_script(p);
    assert!(wide.contains("$_.Action -eq 'Allow' -and $_.Group -ne $g"));
    assert!(wide.contains("Get-NetFirewallPortFilter | Where-Object { [string]$_.LocalPort -eq 'Any' }"));
    assert!(wide.ends_with("| Remove-NetFirewallRule"));
    // Read from where the rules can be changed; the check reads what Windows does.
    for s in [s, all, wide] {
        assert!(
            s.contains("-PolicyStore PersistentStore") && s.starts_with("$ErrorActionPreference = 'Stop';")
        );
    }
    assert!(check_script().contains("-PolicyStore ActiveStore") && check_script().contains(WIDE));
}

#[test]
fn a_path_is_never_part_of_a_script() {
    // PowerShell takes all of these as quotes: any of them could end a quoted path.
    let evil = "C:\\it's\u{2019}\u{2018}\u{201a}\u{201b}\\x\u{2019}; Write-Output (40+2); \u{2019}.exe";
    let program = Path::new(evil);
    let list = openings(ServerKind::Http, 8080);
    let all = [
        open_script(program, &list),
        close_script(program, Some(&list), true),
        close_script(program, None, false),
        wide_script(program),
    ];
    for inner in &all {
        assert!(!inner.contains("40+2") && !inner.contains('\u{2019}'), "{inner}");
        assert!(inner.contains("FromBase64String"), "{inner}");
        let c = powershell(&elevate_script(inner), program);
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(!args.iter().any(|a| a.contains("40+2")) && args.contains(&"-EncodedCommand".to_string()));
    }
    let check = powershell(&check_script(), program);
    let env: Vec<_> = check.get_envs().filter_map(|(k, v)| Some((k.to_owned(), v?.to_owned()))).collect();
    assert!(env.iter().any(|(k, v)| k == PROGRAM_VAR && v == program.as_os_str()));
    assert!(check_script().contains(&format!("$p = $env:{PROGRAM_VAR};")));
}

#[test]
fn a_no_at_windows_question_is_told_apart_from_a_failure() {
    let s = elevate_script("x");
    assert!(s.contains("if ($c.NativeErrorCode -eq 1223) { exit 2 }") && s.contains("exit 1 }"), "{s}");
    assert!(s.ends_with("if (-not $p -or $p.ExitCode -ne 0) { exit 1 }; exit 0"), "{s}");
    assert!(s.contains(&format!("-FilePath $env:{POWERSHELL_VAR} -Verb RunAs -Wait")));
    assert_eq!(windows_outcome(Ok(said(0, "", ""))), Ok(()));
    assert_eq!(windows_outcome(Ok(said(2, "", ""))), Err(Trouble::SaidNo));
    assert_eq!(windows_outcome(Ok(said(1, "", ""))), Err(Trouble::Failed));
    assert_eq!(windows_outcome(Ok(Ran::default())), Err(Trouble::Failed));
}

#[test]
fn windows_own_powershell_is_named_in_full() {
    let c = powershell(&check_script(), Path::new("x.exe"));
    let program = Path::new(c.get_program());
    assert!(program.ends_with(r"System32\WindowsPowerShell\v1.0\powershell.exe") || !cfg!(windows));
    #[cfg(windows)]
    assert!(program.is_absolute(), "{}", program.display());
}

#[test]
fn the_check_is_read_strictly() {
    // Public networks, others, rules for every port, the organisation's blocking rules, networks ignoring local rules.
    let r = read("noise\r\nshellglow 0 1 2 0 0\r\n").unwrap();
    assert_eq!(r, Reading { public_only: false, wide: 2, organisation: false });
    assert!(read("shellglow 1 0 0 0 0").unwrap().public_only);
    // A Public link beside a Private network isn't the network.
    assert!(!read("shellglow 1 1 0 0 0").unwrap().public_only);
    assert!(read("shellglow 0 1 0 1 0").unwrap().organisation);
    assert!(read("shellglow 0 1 0 0 3").unwrap().organisation);
    assert_eq!(read("shellglow 0 1 0 0"), None);
    assert_eq!(read(""), None);
}

/// What the read of the blocking rules answers: the places, among those asked about, that are blocked.
fn blocked(which: &str) -> Ran {
    said(0, &format!("shellglow-blocked {which}\r\n"), "")
}

#[test]
fn only_the_openings_a_block_covers_are_marked_blocked() {
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    // FTP asks for its control port and its passive range; the person's block covers the range only.
    fake.answer(Ok(said(3, "", "")));
    fake.answer(Ok(blocked("1")));
    assert_eq!(k.open_for(ServerKind::Ftp, 2121), Ok(Reach::Blocked));
    let ways = openings(ServerKind::Ftp, 2121);
    let flags: Vec<bool> = ways.iter().map(|o| k.state().rule(o).unwrap().blocked).collect();
    assert_eq!(flags, [false, true]);
}

#[test]
fn a_server_that_takes_a_port_over_reads_the_block_again() {
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    fake.answer(Ok(said(3, "", "")));
    fake.answer(Ok(blocked("0")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Blocked));
    // The person took their block away while the first server still holds the rule.
    fake.answer(Ok(blocked("")));
    fake.forget_calls();
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    assert!(!k.is_blocked(ServerKind::Http));
    // Read without asking for an administrator.
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].env.iter().all(|(name, _)| name != WAIT_FOR_ADMIN), "{:?}", calls[0].env);
}

#[test]
fn a_block_is_read_again_while_the_server_runs() {
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    fake.answer(Ok(said(3, "", "")));
    fake.answer(Ok(blocked("0")));
    let lease = k.lease(ServerKind::Http, 8080);
    // Still there, then a read that fails: neither changes anything.
    fake.answer(Ok(blocked("0")));
    assert!(!k.refresh(lease));
    fake.answer(Ok(said(1, "", "denied")));
    assert!(!k.refresh(lease));
    assert!(k.is_blocked(ServerKind::Http));
    // Gone: the server is reachable, and Shellglow's rule is still held for it.
    fake.answer(Ok(blocked("")));
    assert!(k.refresh(lease));
    assert!(k.is_open(ServerKind::Http) && !k.is_blocked(ServerKind::Http));
    // Nothing blocked: nothing more is read.
    fake.forget_calls();
    assert!(!k.refresh(lease));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn a_running_server_hears_that_its_block_went_until_it_stops() {
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    let k = Arc::new(k);
    fake.answer(Ok(said(3, "", "")));
    fake.answer(Ok(blocked("0")));
    let lease = k.lease(ServerKind::Http, 8080);
    fake.answer(Ok(blocked("")));
    let (tell, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let changed = move || {
        let _ = tell.send(());
    };
    let watching = tokio::spawn(k.clone().watch(lease, std::time::Duration::from_millis(10), changed));
    let wait = std::time::Duration::from_secs(20);
    tokio::time::timeout(wait, heard.recv()).await.unwrap().unwrap();
    assert!(k.is_open(ServerKind::Http));
    k.release(&[lease]).unwrap();
    tokio::time::timeout(wait, watching).await.unwrap().unwrap();
}

#[cfg(windows)]
#[test]
fn windows_reads_which_openings_a_block_covers() {
    let program = Path::new(r"C:\x.exe");
    let script = format!(
        "function Get-NetFirewallApplicationFilter {{ [pscustomobject]@{{ Program = 'C:\\x.exe' }} }}; \
         function Get-NetFirewallRule {{ process {{ [pscustomobject]@{{ Enabled = 'True'; Direction = 'Inbound'; \
         Action = 'Block'; Profile = 'Private' }} }} }}; \
         function Get-NetFirewallPortFilter {{ process {{ [pscustomobject]@{{ Protocol = 'TCP'; \
         LocalPort = '50110' }} }} }}; {}",
        blocked_script(&openings(ServerKind::Ftp, 2121))
    );
    let out = powershell(&script, program).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "shellglow-blocked 1");
}

#[test]
fn windows_opens_on_start_and_closes_on_stop_with_one_question_each() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    *fake.watch.lock().unwrap() = Some(ledger.clone());
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].program.ends_with("powershell.exe"));
    // Written down before Windows is asked: a crash while it waits can't leave the rule unknown.
    assert!(calls[0].watched);
    let inner = inner_of(&calls[0]);
    assert!(inner.contains("-DisplayName 'Shellglow servers: HTTP TCP 8080'"), "{inner}");
    assert!(k.is_open(ServerKind::Http) && !k.is_open(ServerKind::Ftp));
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        written.contains("system windows\n") && written.contains("open http tcp 8080 8080\n"),
        "{written}"
    );
    // Open already: nothing is asked again.
    fake.forget_calls();
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    assert!(fake.calls().is_empty());
    // The server stops.
    assert_eq!(k.close(&[ServerKind::Http]), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let inner = inner_of(&calls[0]);
    // The last server open takes the Public networks' rule with it.
    let names =
        "$_.DisplayName -in @('Shellglow servers: HTTP TCP 8080','Shellglow servers: Public networks')";
    assert!(inner.contains(names), "{inner}");
    assert!(!k.is_open(ServerKind::Http));
    assert!(!ledger.exists());
    // Closing what isn't open asks nothing.
    fake.forget_calls();
    assert_eq!(k.close(&[ServerKind::Http]), Ok(()));
    assert!(fake.calls().is_empty());
}

#[test]
fn turning_sharing_off_or_quitting_closes_everything_with_one_question() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    k.open_for(ServerKind::Http, 8080).unwrap();
    k.open_for(ServerKind::Tftp, 69).unwrap();
    // One stopping while the other runs leaves the Public networks' rule to the other.
    fake.forget_calls();
    k.close(&[ServerKind::Tftp]).unwrap();
    assert!(inner_of(&fake.calls()[0]).contains("-in @('Shellglow servers: TFTP UDP 69') })"));
    k.open_for(ServerKind::Tftp, 69).unwrap();
    fake.forget_calls();
    assert_eq!(k.close_all(), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let inner = inner_of(&calls[0]);
    let names = "'Shellglow servers: HTTP TCP 8080','Shellglow servers: TFTP UDP 69','Shellglow servers: Public networks'";
    assert!(inner.contains(names), "{inner}");
    assert!(!k.is_open(ServerKind::Http) && !k.is_open(ServerKind::Tftp) && !ledger.exists());
    // Quitting with nothing open asks nothing.
    fake.forget_calls();
    assert_eq!(k.close_all(), Ok(()));
    assert!(fake.calls().is_empty());
}

#[test]
fn a_no_leaves_nothing_open_and_nothing_counted() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    fake.answer(Ok(said(2, "", "")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Err(Trouble::SaidNo));
    assert!(!k.is_open(ServerKind::Http) && !ledger.exists());
    // A No when closing keeps it known (and written down), to be closed later.
    k.open_for(ServerKind::Http, 8080).unwrap();
    fake.answer(Ok(said(2, "", "")));
    assert_eq!(k.close_all(), Err(Trouble::SaidNo));
    assert!(ledger.exists());
    fake.forget_calls();
    assert_eq!(k.close_all(), Ok(()));
    assert_eq!(fake.calls().len(), 1);
    assert!(!ledger.exists());
}

#[test]
fn what_a_crash_left_open_on_windows_is_closed_at_the_next_start() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    std::fs::write(&ledger, "shellglow-firewall 1\nsystem windows\nopen http tcp 8080 8080\n").unwrap();
    assert!(k.has_leftovers());
    fake.answer(Ok(said(2, "", "")));
    assert_eq!(k.clean_leftovers(), Err(Trouble::SaidNo));
    assert!(k.has_leftovers(), "kept for the next try");
    fake.forget_calls();
    assert_eq!(k.clean_leftovers(), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    // Nothing is open in this run yet: the whole group goes, still only this program's.
    assert!(
        inner_of(&calls[0]).ends_with("@($mine | Where-Object { $_.Group -eq $g }) | Remove-NetFirewallRule")
    );
    assert!(!k.has_leftovers());
    // No ledger: nothing to do.
    fake.forget_calls();
    assert_eq!(k.clean_leftovers(), Ok(()));
    assert!(fake.calls().is_empty());
}

#[test]
fn the_old_rule_for_every_port_can_be_taken_away() {
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    fake.answer(Ok(said(0, "shellglow 0 1 1 0 0\n", "")));
    assert_eq!(k.check(), Some(Reading { public_only: false, wide: 1, organisation: false }));
    assert_eq!(k.remove_wide(), Ok(()));
    assert_eq!(inner_of(&fake.calls()[1]), wide_script(Path::new(r"C:\Apps\shellglow.exe")));
    // Not on Linux.
    let (linux, _) = keeper(Os::Linux, &fake);
    assert_eq!(linux.check(), None);
    assert_eq!(linux.remove_wide(), Err(Trouble::Failed));
}

// ---- Linux ----

const ARCH_NFT: &str = "#!/usr/bin/nft -f\n\ndestroy table inet filter\ntable inet filter {\n  chain input {\n    type \
     filter hook input priority filter\n    policy drop\n\n    ct state {established, related} accept comment \"allow \
     tracked connections\"\n    tcp dport ssh accept\n    pkttype host limit rate 5/second counter reject with icmpx \
     type admin-prohibited\n    counter\n  }\n  chain forward {\n    type filter hook forward priority filter\n    \
     policy drop\n  }\n}\n";
const DEBIAN_NFT: &str = "#!/usr/sbin/nft -f\n\nflush ruleset\n\ntable inet filter {\n\tchain input {\n\t\ttype \
     filter hook input priority filter;\n\t}\n\tchain forward {\n\t\ttype filter hook forward priority filter;\n\t\t\
     policy drop;\n\t}\n}\n";

fn firewalld() -> Arc<Fake> {
    let fake = Arc::new(Fake::with(&["/usr/bin/firewall-cmd", "/usr/bin/pkexec"], &[]));
    fake.answer(Ok(said(0, "running\n", "")));
    fake
}

#[test]
fn firewalld_opens_at_run_time_only_and_closes_the_same_ports() {
    let fake = firewalld();
    let (k, _) = keeper(Os::Linux, &fake);
    assert_eq!(k.system(), System::Firewalld);
    assert_eq!(k.open_for(ServerKind::Ftp, 2121), Ok(Reach::Opened));
    let calls = fake.calls();
    assert_eq!(calls[0].args, ["--state"]);
    let add = &calls[1];
    assert_eq!(add.program, "/usr/bin/pkexec");
    assert_eq!(add.args, ["/usr/bin/firewall-cmd", "--add-port=2121/tcp", "--add-port=50100-50199/tcp"]);
    // In English, so what it says can be read.
    assert!(add.env.contains(&("LC_ALL".into(), "C".into())));
    fake.forget_calls();
    k.close(&[ServerKind::Ftp]).unwrap();
    assert_eq!(
        fake.calls()[0].args,
        ["/usr/bin/firewall-cmd", "--remove-port=2121/tcp", "--remove-port=50100-50199/tcp"]
    );
    assert!(!k.is_open(ServerKind::Ftp));
}

#[test]
fn a_port_firewalld_had_open_already_is_left_open() {
    let fake = firewalld();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(said(0, "success\n", "Warning: ALREADY_ENABLED: '8080:tcp' already in 'public'\n")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    assert!(k.is_open(ServerKind::Http) && !ledger.exists());
    fake.forget_calls();
    k.close(&[ServerKind::Http]).unwrap();
    assert!(fake.calls().is_empty() && !k.is_open(ServerKind::Http));
    // `18080:tcp` isn't `8080:tcp`.
    let o = openings(ServerKind::Http, 8080)[0];
    assert!(!already_enabled("Warning: ALREADY_ENABLED: 18080:tcp", &o));
    assert!(!already_enabled("Warning: NOT_ENABLED: 8080:tcp", &o));
    assert!(already_enabled("Warning: ALREADY_ENABLED: 8080:tcp", &o));
}

fn ufw() -> Arc<Fake> {
    Arc::new(Fake::with(
        &["/usr/sbin/ufw", "/usr/bin/pkexec"],
        &[(UFW_CONF, "# comment\nENABLED=yes\nLOGLEVEL=low\n")],
    ))
}

const ACTIVE: &str = "Status: active";

/// What [`UFW_OPEN`] says when ufw lists `status`: for each rule, what ufw said adding it, or None when a rule for
/// it was there already.
fn ufw_opened(status: &str, rules: &[Option<&str>]) -> Ran {
    let mut out = format!("shellglow-ufw status\n{status}\n");
    for (n, rule) in (1..).zip(rules) {
        match rule {
            Some(ufw) => {
                out.push_str(&format!("shellglow-ufw rule {n} adding\n{ufw}shellglow-ufw rule {n} added\n"))
            }
            None => out.push_str(&format!("shellglow-ufw rule {n} held\n")),
        }
    }
    said(0, &out, "")
}

/// The script and its words, of a call to the administrator's shell for ufw.
fn ufw_words(c: &Call) -> (String, Vec<String>) {
    assert_eq!(c.program, PKEXEC);
    assert_eq!(c.args[..2], [SH, "-c"]);
    assert_eq!(c.args[3..5], ["shellglow-ufw", "/usr/sbin/ufw"]);
    (c.args[2].clone(), c.args[5..].to_vec())
}

#[test]
fn ufw_adds_a_commented_rule_and_deletes_exactly_that_rule() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    assert_eq!(k.system(), System::Ufw);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n"), Some("Rule added\nRule added (v6)\n")])));
    assert_eq!(k.open_for(ServerKind::Ftp, 2121), Ok(Reach::Opened));
    let calls = fake.calls();
    // One question: ufw's list and both rules, in one script, the ports and protocols as its words.
    assert_eq!(calls.len(), 1);
    let (script, words) = ufw_words(&calls[0]);
    assert_eq!(script, UFW_OPEN);
    assert_eq!(words, ["tcp", "2121", "tcp", "50100:50199"]);
    assert!(std::fs::read_to_string(&ledger).unwrap().contains("open ftp tcp 50100 50199\n"));
    fake.forget_calls();
    k.close_all().unwrap();
    // One question for both deletes too.
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let (script, words) = ufw_words(&calls[0]);
    assert_eq!(script, UFW_CLEAN);
    assert_eq!(words, ["open", "any", "tcp", "2121", "open", "any", "tcp", "50100:50199"]);
    assert!(!ledger.exists());
}

#[test]
fn a_ufw_open_that_fails_part_way_keeps_what_was_added() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    let mut out = ufw_opened(ACTIVE, &[Some("Rule added\n")]).out;
    out.push_str("shellglow-ufw rule 2 adding\nERROR: Bad port\n");
    fake.answer(Ok(said(1, &out, "")));
    assert_eq!(k.open_for(ServerKind::Ftp, 2121), Err(Trouble::Failed));
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(written.contains("open ftp tcp 2121 2121\n") && !written.contains("50100"), "{written}");
    fake.forget_calls();
    k.close_all().unwrap();
    assert_eq!(ufw_words(&fake.calls()[0]).1, ["open", "any", "tcp", "2121"]);
}

#[test]
fn a_rule_ufw_had_already_is_never_deleted() {
    let fake = ufw();
    let (k, _) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(
        ACTIVE,
        &[Some("Skipping adding existing rule\nSkipping adding existing rule (v6)\n")],
    )));
    k.open_for(ServerKind::Ssh, 8022).unwrap();
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule updated\n")])));
    k.open_for(ServerKind::Http, 8080).unwrap();
    fake.forget_calls();
    k.close_all().unwrap();
    assert!(fake.calls().is_empty());
    assert_eq!(ufw_added("Skipping adding existing rule\nSkipping adding existing rule (v6)\n"), None);
    assert_eq!(ufw_added("Rule updated\n"), None);
    assert!(ufw_enabled("ENABLED=\"yes\"") && !ufw_enabled("ENABLED=no") && !ufw_enabled("#ENABLED=yes"));
}

#[test]
fn polkit_s_answers_are_told_apart() {
    let fake = ufw();
    let (k, _) = keeper(Os::Linux, &fake);
    fake.answer(Ok(said(126, "", "Error executing command as another user: Not authorized")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Err(Trouble::SaidNo));
    fake.answer(Ok(said(127, "", "")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Err(Trouble::NotAllowed));
    fake.answer(Err(std::io::ErrorKind::NotFound.into()));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Err(Trouble::NotAllowed));
    fake.answer(Ok(said(1, "", "ERROR: Bad port")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Err(Trouble::Failed));
    assert!(!k.is_open(ServerKind::Http));
}

fn nftables(conf: &str) -> Arc<Fake> {
    let fake = Arc::new(Fake::with(
        &["/usr/bin/systemctl", "/usr/sbin/nft", "/usr/bin/pkexec"],
        &[(NFT_CONF, conf), (BOOT_ID, "0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1\n")],
    ));
    fake.answer(Ok(said(3, "active\ninactive\ninactive\ninactive\n", "")));
    fake
}

#[test]
fn nftables_keeps_shellglow_s_ports_in_a_chain_of_its_own() {
    let fake = nftables(ARCH_NFT);
    let (k, ledger) = keeper(Os::Linux, &fake);
    assert_eq!(k.system(), System::Nftables);
    assert_eq!(
        fake.calls()[0].args,
        ["is-active", "nftables", "iptables", "ip6tables", "netfilter-persistent"]
    );
    fake.answer(Ok(said(0, "add chain inet filter shellglow_servers\ninsert rule inet filter input jump shellglow_servers # handle 27\n", "")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    // No jump is known: any left by an earlier run are found and taken away first, in the same question.
    let first = &fake.calls()[1];
    assert_eq!(first.args, reset_args("open"));
    assert_eq!(
        first.input.as_deref(),
        Some(
            "add chain inet filter shellglow_servers\nflush chain inet filter shellglow_servers\nadd rule inet filter \
             shellglow_servers tcp dport 8080 accept\ninsert rule inet filter input jump shellglow_servers\n"
        )
    );
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(written.contains("jump 27\n") && written.contains("boot 0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1\n"));
    // A second server: the chain is written whole, and jumped to once.
    k.open_for(ServerKind::Dns, 8053).unwrap();
    assert_eq!(fake.calls()[2].args, ["/usr/sbin/nft", "-e", "-a", "-f", "-"]);
    assert_eq!(
        fake.calls()[2].input.as_deref(),
        Some(
            "flush chain inet filter shellglow_servers\nadd rule inet filter shellglow_servers tcp dport 8080 \
             accept\nadd rule inet filter shellglow_servers udp dport 8053 accept\n"
        )
    );
    k.close(&[ServerKind::Http]).unwrap();
    assert_eq!(
        fake.calls()[3].input.as_deref(),
        Some(
            "flush chain inet filter shellglow_servers\nadd rule inet filter shellglow_servers udp dport 8053 accept\n"
        )
    );
    // The last one: the chain and the jump to it go.
    k.close_all().unwrap();
    assert_eq!(fake.calls()[4].input.as_deref(), Some(nft_close_batch(27).as_str()));
    assert_eq!(
        nft_close_batch(27),
        "flush chain inet filter shellglow_servers\ndelete rule inet filter input handle 27\ndelete chain inet \
         filter shellglow_servers\n"
    );
    assert!(!ledger.exists() && !k.is_open(ServerKind::Dns));
}

#[test]
fn nftables_leftovers_are_closed_by_handle_only_in_the_same_start_of_linux() {
    let boot = "0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1";
    let saved = format!("{ARCH_NFT}table inet filter {{\n  chain shellglow_servers {{\n  }}\n}}\n");
    for (written, same) in [(boot, true), ("1111", false)] {
        let fake = nftables(&saved);
        let (k, ledger) = keeper(Os::Linux, &fake);
        k.system();
        let text = format!(
            "shellglow-firewall 1\nsystem nftables\nboot {written}\njump 27\nopen http tcp 8080 8080\n"
        );
        std::fs::write(&ledger, text).unwrap();
        assert_eq!(k.clean_leftovers(), Ok(()));
        let asked: Vec<_> = fake.calls().into_iter().filter(|c| c.program == PKEXEC).collect();
        if same {
            assert_eq!(
                asked.iter().filter_map(|c| c.input.clone()).collect::<Vec<_>>(),
                [nft_close_batch(27)]
            );
        } else {
            // After a restart the handle means nothing, but a saved ruleset may have kept Shellglow's chain: its
            // jumps are found by listing the input chain, and taken away.
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].args, reset_args("close"));
            assert_eq!(asked[0].input, None);
        }
        assert!(!ledger.exists());
    }
}

#[test]
fn ufw_leftovers_are_deleted_with_one_question() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(
        &ledger,
        "shellglow-firewall 1\nsystem ufw\nopen ssh tcp 8022 8022\nopen tftp udp 8069 8069\npending http tcp 8080 \
         8080\n",
    )
    .unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let (script, words) = ufw_words(&calls[0]);
    assert_eq!(script, UFW_CLEAN);
    assert_eq!(
        words,
        ["open", "any", "tcp", "8022", "open", "any", "udp", "8069", "pending", "any", "tcp", "8080"]
    );
    assert!(!ledger.exists());
    // A delete that failed (the script tells one found gone already apart) or a No keeps everything written down.
    for (code, cleaned) in [(1, Err(Trouble::Failed)), (126, Err(Trouble::SaidNo))] {
        let fake = ufw();
        let (k, ledger) = keeper(Os::Linux, &fake);
        std::fs::write(&ledger, "shellglow-firewall 1\nsystem ufw\nopen ssh tcp 8022 8022\n").unwrap();
        fake.answer(Ok(said(code, "", "")));
        assert_eq!(k.clean_leftovers(), cleaned);
        assert_eq!((fake.calls().len(), ledger.exists()), (1, cleaned.is_err()));
    }
}

#[test]
fn without_a_firewall_nothing_is_asked() {
    let fake = Arc::new(Fake::with(&["/usr/bin/pkexec"], &[]));
    let (k, ledger) = keeper(Os::Linux, &fake);
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::NoFirewall));
    assert_eq!(k.known_system(), Some(System::None));
    assert!(fake.calls().is_empty() && !ledger.exists());
    // nftables that lets everything in.
    let fake = nftables(DEBIAN_NFT);
    let (k, _) = keeper(Os::Linux, &fake);
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::NoFirewall));
    // Nowhere else to look either.
    let (k, _) = keeper(Os::Other, &Arc::new(Fake::default()));
    assert_eq!(k.system(), System::None);
}

#[test]
fn a_firewall_shellglow_can_t_change_is_only_named() {
    let fake = Arc::new(Fake::with(&["/usr/bin/systemctl", "/usr/bin/pkexec"], &[]));
    fake.answer(Ok(said(3, "inactive\nactive\ninactive\ninactive\n", "")));
    let (k, _) = keeper(Os::Linux, &fake);
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Unmanaged));
    assert_eq!(fake.calls().len(), 1, "only the question which firewall is on");
    // nftables with rules of the person's own.
    let own = "table ip mine {\n chain incoming {\n type filter hook input priority 0; policy drop;\n }\n}\n";
    let fake = nftables(own);
    let (k, _) = keeper(Os::Linux, &fake);
    assert_eq!(k.system(), System::Unmanaged);
}

#[test]
fn the_nftables_ruleset_is_read_for_its_input_chain() {
    assert_eq!(nft_conf(ARCH_NFT), NftConf::Drops);
    assert_eq!(nft_conf(DEBIAN_NFT), NftConf::Accepts, "only forward drops");
    assert_eq!(nft_conf("include \"/etc/nftables.d/*.nft\"\n"), NftConf::Unknown);
    assert_eq!(
        nft_conf("table inet filter {\n chain input {\n policy accept; # policy drop\n }\n}"),
        NftConf::Accepts
    );
    assert_eq!(nft_handle("insert rule inet filter input jump shellglow_servers # handle 31\n"), Some(31));
    assert_eq!(nft_handle("add rule inet filter shellglow_servers tcp dport 1 accept # handle 3\n"), None);
}

#[test]
fn the_ledger_is_read_strictly() {
    let l = Ledger {
        system: System::Ufw,
        boot: Some("ab-12".into()),
        jump: Some(4),
        open: openings(ServerKind::Ftp, 21).into_iter().zip([Half::Both, Half::V6]).collect(),
        pending: openings(ServerKind::Dns, 53),
        public: true,
    };
    assert!(l.text().contains("pending dns udp 53 53\n") && l.text().contains("\npublic\n"), "{}", l.text());
    assert_eq!(Ledger::parse(&l.text()), Some(l));
    let odd_pending = "shellglow-firewall 1\nsystem ufw\npending dns udp 53 53 v4\npending dns udp 0 0\n";
    assert!(Ledger::parse(odd_pending).unwrap().pending.is_empty());
    assert_eq!(Ledger::parse("something else\nsystem ufw\n"), None);
    assert_eq!(Ledger::parse("shellglow-firewall 1\n"), None, "no system");
    let odd = "shellglow-firewall 1\nsystem windows\nopen http tcp 0 0\nopen http sctp 1 1\nopen nobody tcp 1 1\n\
               open http tcp 9 8\nboot $(reboot)\nopen dns udp 53 53\n";
    let read = Ledger::parse(odd).unwrap();
    assert_eq!(read.openings(), openings(ServerKind::Dns, 53));
    assert!(
        Ledger::parse("shellglow-firewall 1\nsystem ufw\nopen dns udp 53 53 v5\n").unwrap().open.is_empty()
    );
    assert_eq!(read.boot, None);
}

/// What the administrator's shell is told to run when Shellglow's jumps must be found by listing them.
fn reset_args(mode: &str) -> Vec<String> {
    ["/bin/sh", "-c", NFT_RESET, "shellglow-nft", "/usr/sbin/nft", mode].map(String::from).into()
}

#[test]
fn nftables_leftovers_whose_jump_was_never_heard_are_found_by_listing() {
    // Shellglow ended after writing the ledger and before nft told it the jump's handle.
    let fake = nftables(ARCH_NFT);
    let (k, ledger) = keeper(Os::Linux, &fake);
    k.system();
    std::fs::write(
        &ledger,
        "shellglow-firewall 1\nsystem nftables\nboot 0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1\nopen http tcp 8080 8080\n",
    )
    .unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    let calls = fake.calls();
    let reset = calls.iter().find(|c| c.program == PKEXEC).expect("the input chain is listed");
    assert_eq!(reset.args, reset_args("close"));
    assert_eq!(reset.input, None);
    assert!(!ledger.exists());
}

#[test]
fn nftables_leftovers_that_can_t_be_confirmed_gone_stay_written_down() {
    let fake = nftables(ARCH_NFT);
    let (k, ledger) = keeper(Os::Linux, &fake);
    let text = "shellglow-firewall 1\nsystem nftables\nboot 0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1\njump 27\nopen \
                http tcp 8080 8080\n";
    std::fs::write(&ledger, text).unwrap();
    k.system();
    // The handle is another rule's now, and the listing fails too.
    fake.answer(Ok(said(1, "", "Error: Could not process rule: No such file or directory")));
    fake.answer(Ok(said(1, "", "")));
    assert_eq!(k.clean_leftovers(), Err(Trouble::Failed));
    assert!(ledger.exists(), "the next start tries again");
    let inputs: Vec<_> = fake.calls().into_iter().map(|c| c.args).collect();
    assert_eq!(inputs.last(), Some(&reset_args("close")));
}

#[test]
fn an_nftables_close_that_fails_is_never_taken_as_closed() {
    let fake = nftables(ARCH_NFT);
    let (k, ledger) = keeper(Os::Linux, &fake);
    k.system();
    fake.answer(Ok(said(0, "insert rule inet filter input jump shellglow_servers # handle 27\n", "")));
    k.open_for(ServerKind::Http, 8080).unwrap();
    fake.forget_calls();
    // The batch fails (a second jump still points at the chain), and so does finding the jumps.
    fake.answer(Ok(said(1, "", "Error: Could not process rule: Device or resource busy")));
    fake.answer(Ok(said(1, "", "")));
    assert_eq!(k.close_all(), Err(Trouble::Failed));
    assert!(k.known() == 1 && ledger.exists(), "its port may still be open");
    let calls = fake.calls();
    assert_eq!(calls.first().and_then(|c| c.input.clone()), Some(nft_close_batch(27)));
    assert_eq!(calls.get(1).map(|c| c.args.clone()), Some(reset_args("close")));
    // Asked again: every jump is found by listing, and only then is it closed.
    fake.forget_calls();
    assert_eq!(k.close_all(), Ok(()));
    assert_eq!(fake.calls().first().map(|c| c.args.clone()), Some(reset_args("close")));
    assert!(!k.is_open(ServerKind::Http) && !ledger.exists());
}

#[test]
fn a_failed_nftables_batch_starts_shellglow_s_chain_afresh() {
    let fake = nftables(ARCH_NFT);
    let (k, _) = keeper(Os::Linux, &fake);
    k.system();
    fake.answer(Ok(said(0, "insert rule inet filter input jump shellglow_servers # handle 27\n", "")));
    k.open_for(ServerKind::Http, 8080).unwrap();
    // Its chain went (the firewall was loaded again): the batch fails, and the chain is made again.
    fake.answer(Ok(said(1, "", "Error: No such file or directory")));
    fake.answer(Ok(said(0, "insert rule inet filter input jump shellglow_servers # handle 40\n", "")));
    k.open_for(ServerKind::Dns, 8053).unwrap();
    let calls = fake.calls();
    let last = calls.last().unwrap();
    assert_eq!(last.args, reset_args("open"));
    assert_eq!(
        last.input.as_deref(),
        Some(
            nft_batch(&[openings(ServerKind::Http, 8080)[0], openings(ServerKind::Dns, 8053)[0]], None)
                .as_str()
        )
    );
    assert!(k.is_open(ServerKind::Http) && k.is_open(ServerKind::Dns));
    fake.forget_calls();
    k.close_all().unwrap();
    assert_eq!(fake.calls()[0].input.as_deref(), Some(nft_close_batch(40).as_str()));
}

#[test]
fn the_script_that_finds_the_jumps_names_only_shellglow_s_chain() {
    assert!(NFT_RESET.contains(&format!("'jump {NFT_CHAIN} # handle '")));
    assert!(NFT_RESET.contains(&format!("delete chain inet filter {NFT_CHAIN}")));
    // Nothing from outside is part of its text: the tool and what to do come as arguments.
    assert!(!NFT_RESET.contains("/usr/") && NFT_RESET.contains("\"$1\"") && NFT_RESET.contains("\"$2\""));
}

#[test]
fn ufw_s_ipv4_and_ipv6_rules_are_shellglow_s_each_on_its_own() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    // IPv4 added; the same rule for IPv6 was there already.
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\nSkipping adding existing rule (v6)\n")])));
    k.open_for(ServerKind::Ssh, 8022).unwrap();
    assert!(std::fs::read_to_string(&ledger).unwrap().contains("open ssh tcp 8022 8022 v4\n"));
    fake.forget_calls();
    k.close_all().unwrap();
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "the rule Shellglow added goes");
    assert_eq!(ufw_words(&calls[0]).1, ["open", "0.0.0.0/0", "tcp", "8022"]);
    // The other way round: only the IPv6 one.
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Skipping adding existing rule\nRule added (v6)\n")])));
    k.open_for(ServerKind::Http, 8080).unwrap();
    fake.forget_calls();
    k.close_all().unwrap();
    assert_eq!(ufw_words(&fake.calls()[0]).1, ["open", "::/0", "tcp", "8080"]);
    // Without IPv6, the one rule is the whole of it.
    assert_eq!(ufw_added("Rule added\n"), Some(Half::Both));
    assert_eq!(ufw_added("Rule added\nRule added (v6)\n"), Some(Half::Both));
    assert_eq!(ufw_added("Rule updated\nRule updated (v6)\n"), None);
}

#[test]
fn half_a_ufw_rule_left_over_is_deleted_as_that_half() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(&ledger, "shellglow-firewall 1\nsystem ufw\nopen tftp udp 8069 8069 v6\n").unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(ufw_words(&calls[0]).1, ["open", "::/0", "udp", "8069"]);
}

#[test]
fn each_ufw_rule_is_written_down_before_ufw_is_asked() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    *fake.watch.lock().unwrap() = Some(ledger.clone());
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n"), Some("Rule added\n")])));
    assert_eq!(k.open_for(ServerKind::Ftp, 2121), Ok(Reach::Opened));
    let calls = fake.calls();
    // A crash while it waits for the administrator's yes can't leave either rule unknown.
    assert_eq!(calls.len(), 1);
    let seen = calls[0].seen.clone().unwrap();
    assert!(
        seen.contains("pending ftp tcp 2121 2121\n") && seen.contains("pending ftp tcp 50100 50199\n"),
        "{seen}"
    );
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        written.contains("open ftp tcp 2121 2121") && written.contains("open ftp tcp 50100 50199"),
        "{written}"
    );
    k.close_all().unwrap();
    assert!(!ledger.exists());
}

#[test]
fn a_ufw_rule_that_was_there_already_leaves_the_ledger_once_heard() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(
        ACTIVE,
        &[Some("Skipping adding existing rule\nSkipping adding existing rule (v6)\n")],
    )));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    // Not Shellglow's: a crash now must not delete it at the next start.
    assert!(!ledger.exists() || !std::fs::read_to_string(&ledger).unwrap().contains("8080"));
}

#[test]
fn a_ufw_rule_is_pending_until_ufw_says_it_added_it() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    *fake.watch.lock().unwrap() = Some(ledger.clone());
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\nRule added (v6)\n")])));
    k.open_for(ServerKind::Http, 8080).unwrap();
    // While ufw is asked, the rule is only pending: it may be one the person had already.
    let seen = fake.calls()[0].seen.clone().unwrap();
    assert!(seen.contains("pending http tcp 8080 8080\n") && !seen.contains("open http"), "{seen}");
    // Once ufw says it added it, it is Shellglow's.
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(written.contains("open http tcp 8080 8080\n") && !written.contains("pending"), "{written}");
}

/// What `ufw status` lists for Shellglow's HTTP rule on 8080, and a rule of the person's own.
const UFW_STATUS: &str = "Status: active\n\nTo                         Action      From\n--                         ------      \
                          ----\n22/tcp                     ALLOW       Anywhere\n8080/tcp                   ALLOW       \
                          Anywhere                   # shellglow-server\n22/tcp (v6)                ALLOW       \
                          Anywhere (v6)\n8080/tcp (v6)              ALLOW       Anywhere (v6)              # \
                          shellglow-server\n";

/// The ways `ufw status` may list Shellglow's HTTP rule written down as pending, and which part of it is
/// Shellglow's to delete.
fn pending_cases() -> Vec<(String, Option<Half>)> {
    vec![
        (UFW_STATUS.to_string(), Some(Half::Both)),
        (UFW_STATUS.replace("8080/tcp                   ALLOW", "8080/tcp  DENY"), Some(Half::V6)),
        (UFW_STATUS.replace("8080/tcp (v6)", "8081/tcp (v6)"), Some(Half::V4)),
        (UFW_STATUS.replace("8080/tcp   ", "18080/tcp  "), Some(Half::V6)),
        // The person's own rule, without Shellglow's comment.
        (UFW_STATUS.replace("# shellglow-server", ""), None),
        (UFW_STATUS.replace("shellglow-server", "shellglow-server2"), None),
    ]
}

#[test]
fn a_pending_ufw_rule_is_deleted_only_when_ufw_shows_it_as_shellglow_s() {
    // Which part, if any, is the script's to tell from ufw's list (see the test in a real shell); Rust's measure
    // of it is this.
    for (status, deleted) in pending_cases() {
        assert_eq!(ufw_listed(&status, &openings(ServerKind::Http, 8080)[0]), deleted, "{status}");
    }
    let pending = "shellglow-firewall 1\nsystem ufw\npending http tcp 8080 8080\n";
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(&ledger, pending).unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    assert_eq!(ufw_words(&fake.calls()[0]).1, ["pending", "any", "tcp", "8080"]);
    assert!(!ledger.exists());
    // A No to the administrator's question keeps it written down, for the next start.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(&ledger, pending).unwrap();
    fake.answer(Ok(said(126, "", "")));
    assert_eq!(k.clean_leftovers(), Err(Trouble::SaidNo));
    assert!(ledger.exists() && fake.calls().len() == 1);
    // Nothing pending: nothing tells the script to read ufw's list.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(&ledger, "shellglow-firewall 1\nsystem ufw\nopen http tcp 8080 8080\n").unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    assert!(!ufw_words(&fake.calls()[0]).1.contains(&"pending".to_string()));
}

#[test]
fn nftables_leftovers_from_another_start_ask_nothing_unless_the_saved_ruleset_names_the_chain() {
    let ledger_text = "shellglow-firewall 1\nsystem nftables\nboot 1111\njump 27\nopen http tcp 8080 8080\n";
    let include = format!("{ARCH_NFT}include \"/etc/nftables.d/extra.nft\"\n");
    for (conf, extra, asks) in [
        (ARCH_NFT.to_string(), None, false),
        (format!("{ARCH_NFT}# chain shellglow_servers\n"), None, true),
        (include.clone(), Some("table inet filter {\n chain shellglow_servers {\n }\n}\n"), true),
        (include.clone(), Some("table inet other {\n}\n"), false),
        (include.clone(), Some("include \"/etc/more.nft\"\n"), true),
        (include, None, false),
        (format!("{ARCH_NFT}include \"/etc/nftables.d/*.nft\"\n"), None, true),
        (format!("{ARCH_NFT}include \"rules.nft\"\n"), None, true),
    ] {
        let mut files = vec![(NFT_CONF, conf.as_str()), (BOOT_ID, "0c8a7c2e\n")];
        if let Some(text) = extra {
            files.push(("/etc/nftables.d/extra.nft", text));
        }
        let fake = Arc::new(Fake::with(&["/usr/bin/systemctl", "/usr/sbin/nft", "/usr/bin/pkexec"], &files));
        let (k, ledger) = keeper(Os::Linux, &fake);
        std::fs::write(&ledger, ledger_text).unwrap();
        assert_eq!(k.clean_leftovers(), Ok(()));
        let asked = fake.calls().iter().any(|c| c.program == PKEXEC);
        assert_eq!(asked, asks, "{conf} {extra:?}");
        assert!(!ledger.exists());
    }
    // Without nft, nothing of nftables' is left to close, in this start or another.
    for boot in ["1111", "0c8a7c2e"] {
        let fake = Arc::new(Fake::with(
            &["/usr/bin/pkexec"],
            &[(NFT_CONF, "chain shellglow_servers"), (BOOT_ID, "0c8a7c2e\n")],
        ));
        let (k, ledger) = keeper(Os::Linux, &fake);
        std::fs::write(&ledger, format!("shellglow-firewall 1\nsystem nftables\nboot {boot}\njump 27\n"))
            .unwrap();
        assert_eq!(k.clean_leftovers(), Ok(()));
        assert!(fake.calls().is_empty() && !ledger.exists());
    }
}

// ---- Fourth review ----

#[test]
fn nftables_on_fedora_is_read_from_its_own_file() {
    const SYSCONFIG: &str = "/etc/sysconfig/nftables.conf";
    // Fedora and RHEL load their ruleset from /etc/sysconfig.
    let fake = Arc::new(Fake::with(
        &["/usr/bin/systemctl", "/usr/sbin/nft", "/usr/bin/pkexec"],
        &[(SYSCONFIG, ARCH_NFT), (BOOT_ID, "0c8a7c2e\n")],
    ));
    fake.answer(Ok(said(3, "active\ninactive\ninactive\ninactive\n", "")));
    let (k, _) = keeper(Os::Linux, &fake);
    assert_eq!(k.system(), System::Nftables);
    // A ruleset saved there with Shellglow's chain in it brings the chain back after another start.
    let ledger_text = "shellglow-firewall 1\nsystem nftables\nboot 1111\njump 27\nopen http tcp 8080 8080\n";
    let saved = format!("{ARCH_NFT}# chain shellglow_servers\n");
    let fake = Arc::new(Fake::with(
        &["/usr/bin/systemctl", "/usr/sbin/nft", "/usr/bin/pkexec"],
        &[(SYSCONFIG, saved.as_str()), (BOOT_ID, "0c8a7c2e\n")],
    ));
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(&ledger, ledger_text).unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    assert!(fake.calls().iter().any(|c| c.program == PKEXEC), "the chain may be back: it is looked for");
}

#[test]
fn a_ruleset_that_can_t_be_read_counts_as_maybe() {
    let ledger_text = "shellglow-firewall 1\nsystem nftables\nboot 1111\njump 27\nopen http tcp 8080 8080\n";
    let include = format!("{ARCH_NFT}include \"/etc/nftables.d/extra.nft\"\n");
    for (broken, conf) in [
        (NFT_CONF, ARCH_NFT.to_string()),
        ("/etc/sysconfig/nftables.conf", ARCH_NFT.to_string()),
        ("/etc/nftables.d/extra.nft", include),
    ] {
        let mut fake = Fake::with(
            &["/usr/bin/systemctl", "/usr/sbin/nft", "/usr/bin/pkexec"],
            &[(NFT_CONF, conf.as_str()), (BOOT_ID, "0c8a7c2e\n")],
        );
        fake.broken.push(PathBuf::from(broken));
        let fake = Arc::new(fake);
        let (k, ledger) = keeper(Os::Linux, &fake);
        std::fs::write(&ledger, ledger_text).unwrap();
        assert_eq!(k.clean_leftovers(), Ok(()));
        assert!(fake.calls().iter().any(|c| c.program == PKEXEC), "{broken}: looked for");
    }
    // Which firewall is on can't be told from a ruleset that can't be read: it is only named.
    let mut fake = Fake::with(&["/usr/bin/systemctl", "/usr/sbin/nft", "/usr/bin/pkexec"], &[]);
    fake.broken.push(PathBuf::from(NFT_CONF));
    let fake = Arc::new(fake);
    fake.answer(Ok(said(3, "active\ninactive\ninactive\ninactive\n", "")));
    let (k, _) = keeper(Os::Linux, &fake);
    assert_eq!(k.system(), System::Unmanaged);
}

#[test]
fn only_a_small_regular_file_is_read() {
    let dir = ledger_path().parent().unwrap().to_path_buf();
    let small = dir.join("small.nft");
    std::fs::write(&small, "table inet filter {}\n").unwrap();
    assert_eq!(SystemRunner.read(&small).unwrap(), "table inet filter {}\n");
    let big = dir.join("big.nft");
    std::fs::write(&big, "#".repeat(MAX_READ as usize + 1)).unwrap();
    for path in [&big, &dir] {
        let e = SystemRunner.read(path).unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "{path:?}");
    }
    let e = SystemRunner.read(&dir.join("missing.nft")).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `ufw status` with a rule of the person's own for 8080/tcp, from any address.
fn ufw_status_with(rule: &str) -> String {
    format!(
        "Status: active\n\nTo                         Action      From\n--                         ------      ----\n\
         {rule}\n"
    )
}

/// The person's own rules for 8080/tcp from any address, and whether each lets others in.
const PERSONS_RULES: [(&str, bool); 12] = [
    ("8080/tcp                   ALLOW       Anywhere                   # mine", true),
    ("8080/tcp                   ALLOW       Anywhere", true),
    ("8080/tcp (v6)              ALLOW       Anywhere (v6)", true),
    ("8080/tcp (v6)              ALLOW IN    Anywhere (v6)", true),
    ("8080/tcp                   LIMIT IN    Anywhere", true),
    ("8080/tcp                   DENY        Anywhere", false),
    ("8080/tcp                   DENY IN     Anywhere", false),
    ("8080/tcp                   REJECT      Anywhere (log)", false),
    ("8080/tcp (v6)              REJECT IN   Anywhere (v6)", false),
    // Without a protocol: for TCP and UDP both.
    ("8080                       DENY        Anywhere", false),
    ("8080 (v6)                  REJECT IN   Anywhere (v6)", false),
    ("8080                       ALLOW       Anywhere", true),
];

/// Rules for the port that aren't the same rule as Shellglow's: its own is added beside them.
const OTHER_RULES: [&str; 7] = [
    "80                         DENY        Anywhere",
    "18080                      DENY        Anywhere",
    "8080/tcp on eth0           ALLOW       Anywhere",
    "8080/tcp                   ALLOW       10.0.0.0/8",
    "8080/udp                   ALLOW       Anywhere",
    "18080/tcp                  ALLOW       Anywhere",
    "8080/tcp                   ALLOW OUT   Anywhere",
];

#[test]
fn a_rule_the_person_has_for_the_port_already_is_never_touched() {
    let http = openings(ServerKind::Http, 8080)[0];
    for (rule, lets_in) in PERSONS_RULES {
        let fake = ufw();
        let (k, ledger) = keeper(Os::Linux, &fake);
        fake.answer(Ok(ufw_opened(&ufw_status_with(rule), &[None])));
        let want = if lets_in { Reach::Opened } else { Reach::Blocked };
        assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(want), "{rule}");
        assert_eq!(ufw_has(&ufw_status_with(rule), &http).map(UfwAction::lets_in), Some(lets_in), "{rule}");
        // Only looked at, in one question: adding the same rule would make ufw rewrite it as Shellglow's.
        assert_eq!(fake.calls().len(), 1, "{rule}");
        assert!(!ledger.exists(), "{rule}: neither Shellglow's nor pending");
        // Reachable, or kept out, as the person's rule says; it isn't asked about again.
        assert_eq!(
            (k.is_open(ServerKind::Http), k.is_blocked(ServerKind::Http)),
            (lets_in, !lets_in),
            "{rule}"
        );
        assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(want), "{rule}");
        fake.forget_calls();
        k.close_all().unwrap();
        assert!(fake.calls().is_empty(), "{rule}");
        assert!(!k.is_blocked(ServerKind::Http));
    }
    // Rules for IPv4 and IPv6 that differ: one that keeps others out counts.
    let both = format!("{}\n8080/tcp (v6)  DENY  Anywhere (v6)", PERSONS_RULES[1].0);
    assert_eq!(ufw_has(&ufw_status_with(&both), &http), Some(UfwAction::Deny));
    let both = format!("8080/tcp  REJECT  Anywhere\n{}", PERSONS_RULES[2].0);
    assert_eq!(ufw_has(&ufw_status_with(&both), &http), Some(UfwAction::Reject));
    for rule in OTHER_RULES {
        assert_eq!(ufw_has(&ufw_status_with(rule), &http), None, "{rule}");
        let fake = ufw();
        let (k, _) = keeper(Os::Linux, &fake);
        fake.answer(Ok(ufw_opened(&ufw_status_with(rule), &[Some("Rule added\nRule added (v6)\n")])));
        assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened), "{rule}");
        assert_eq!(fake.calls().len(), 1, "{rule}");
        assert!(k.is_open(ServerKind::Http) && !k.is_blocked(ServerKind::Http));
    }
    // Looking can be refused like any change; then nothing is added.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(said(126, "", "")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Err(Trouble::SaidNo));
    assert_eq!(fake.calls().len(), 1);
    assert!(!ledger.exists() && !k.is_open(ServerKind::Http));
}

#[test]
fn a_rule_ufw_updated_is_never_taken_as_shellglow_s() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule updated\nRule updated (v6)\n")])));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Opened));
    // Neither open nor pending: a later start must never delete it.
    assert!(!ledger.exists() || !std::fs::read_to_string(&ledger).unwrap().contains("8080"));
    fake.forget_calls();
    k.close_all().unwrap();
    assert!(fake.calls().is_empty());
}

#[test]
fn an_inactive_ufw_is_no_firewall_and_keeps_what_it_can_t_show() {
    // Nothing is let in or kept out while ufw is off: nothing is added.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(said(0, "shellglow-ufw status\nStatus: inactive\nshellglow-ufw inactive\n", "")));
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::NoFirewall));
    assert_eq!(fake.calls().len(), 1);
    assert!(!ledger.exists() && !k.is_open(ServerKind::Http));
    // An inactive ufw lists no rules: a pending one can't be told from the person's, so it stays written down
    // for a later start; what Shellglow is known to have added is deleted.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(
        &ledger,
        "shellglow-firewall 1\nsystem ufw\nopen ssh tcp 8022 8022\npending http tcp 8080 8080\n",
    )
    .unwrap();
    fake.answer(Ok(said(0, "shellglow-ufw inactive\n", "")));
    assert_eq!(k.clean_leftovers(), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(ufw_words(&calls[0]).1, ["open", "any", "tcp", "8022", "pending", "any", "tcp", "8080"]);
    let left = std::fs::read_to_string(&ledger).unwrap();
    assert!(left.contains("pending http tcp 8080 8080\n") && !left.contains("8022"), "{left}");
    // It stays through what this run opens and closes.
    assert_eq!(k.system(), System::Ufw);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n")])));
    assert_eq!(k.open_for(ServerKind::Ssh, 8022), Ok(Reach::Opened));
    let both = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        both.contains("pending http tcp 8080 8080\n") && both.contains("open ssh tcp 8022 8022\n"),
        "{both}"
    );
    k.close_all().unwrap();
    let left = std::fs::read_to_string(&ledger).unwrap();
    assert!(left.contains("pending http tcp 8080 8080\n") && !left.contains("8022"), "{left}");
}

// ---- Fifth review ----

#[test]
fn opening_any_number_of_ufw_rules_or_cleaning_up_asks_once() {
    // DNS plus FTP's two ports: three rules; one question for each server started, one to close them all.
    let fake = ufw();
    let (k, _) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n"), Some("Rule added\n")])));
    k.open_for(ServerKind::Ftp, 2121).unwrap();
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n")])));
    k.open_for(ServerKind::Dns, 5353).unwrap();
    assert_eq!(fake.calls().iter().filter(|c| c.program == PKEXEC).count(), 2, "one per server started");
    fake.forget_calls();
    k.close_all().unwrap();
    assert_eq!(fake.calls().iter().filter(|c| c.program == PKEXEC).count(), 1);
    assert_eq!(ufw_words(&fake.calls()[0]).1.len(), 12);
    // Left over: three open, one pending, one question.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(
        &ledger,
        "shellglow-firewall 1\nsystem ufw\nopen ftp tcp 2121 2121\nopen ftp tcp 50100 50199\nopen dns udp 5353 \
         5353\npending http tcp 8080 8080\n",
    )
    .unwrap();
    assert_eq!(k.clean_leftovers(), Ok(()));
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(fake.calls()[0].program, PKEXEC);
}

/// A POSIX shell to try the scripts in: `sh` on the path, or the one Git for Windows brings.
fn real_sh() -> Option<PathBuf> {
    let works = |p: &Path| Command::new(p).args(["-c", "exit 0"]).output().is_ok_and(|o| o.status.success());
    ["sh", r"C:\Program Files\Git\usr\bin\sh.exe", r"C:\Program Files\Git\bin\sh.exe"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| works(p))
}

/// A ufw that lists `status` (or fails to, with `None`), says it added or deleted each rule (or, when a file `delete`
/// is there, fails to delete, saying what it holds), and writes down its arguments.
struct ShUfw {
    sh: PathBuf,
    dir: PathBuf,
}

impl ShUfw {
    fn new(sh: &Path, status: Option<&str>) -> Self {
        let dir = std::env::temp_dir().join(format!("shellglow-ufw-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(status) = status {
            std::fs::write(dir.join("status"), status).unwrap();
        }
        std::fs::write(
            dir.join("ufw"),
            "#!/bin/sh\nd=$(dirname \"$0\")\nprintf '%s\\n' \"$*\" >>\"$d/log\"\ncase \"$1\" in\n  status) cat \
             \"$d/status\" || exit 1; [ ! -f \"$d/fails\" ] || exit 1 ;;\n  allow) echo 'Rule added'; echo 'Rule added (v6)' ;;\n  delete) [ ! -f \"$d/delete\" ] || \
             { cat \"$d/delete\"; exit 1; }; echo 'Rule deleted' ;;\nesac\n",
        )
        .unwrap();
        let ufw = Self { sh: sh.to_path_buf(), dir };
        let chmod = Command::new(&ufw.sh).args(["-c", "chmod +x \"$1\"", "x", &ufw.tool()]).status().unwrap();
        assert!(chmod.success());
        ufw
    }
    fn tool(&self) -> String {
        self.dir.join("ufw").to_string_lossy().replace('\\', "/")
    }
    /// What the script printed and how it ended, and what ufw was asked, line by line.
    fn run(&self, script: &str, words: &[&str]) -> (Ran, Vec<String>) {
        let out = Command::new(&self.sh)
            .args(["-c", script, "shellglow-ufw", &self.tool()])
            .args(words)
            .output()
            .unwrap();
        let log = std::fs::read_to_string(self.dir.join("log")).unwrap_or_default();
        let ran = Ran {
            code: out.status.code(),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        };
        (ran, log.lines().map(str::to_string).collect())
    }
}

impl Drop for ShUfw {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_ufw_scripts_read_ufw_s_list_as_rust_does_in_a_real_shell() {
    let Some(sh) = real_sh() else {
        eprintln!("no POSIX shell here; skipped");
        return;
    };
    let http = openings(ServerKind::Http, 8080)[0];
    let add = "allow proto tcp from any to any port 8080 comment shellglow-server";
    // Opening: a rule of the person's for the port and protocol from any address is held, never added to.
    let rules = PERSONS_RULES.iter().map(|(r, _)| *r).chain(OTHER_RULES).chain(["", "8080/tcp"]);
    for rule in rules {
        let status = ufw_status_with(rule);
        let ufw = ShUfw::new(&sh, Some(&status));
        let (ran, log) = ufw.run(UFW_OPEN, &["tcp", "8080"]);
        assert_eq!(ran.code, Some(0), "{rule}: {}", ran.err);
        let said = UfwSaid::read(&ran.out);
        let held = ufw_has(&status, &http).is_some();
        assert_eq!(said.held, if held { vec![1] } else { vec![] }, "{rule}: {}", ran.out);
        assert_eq!(said.added.len(), usize::from(!held), "{rule}");
        assert_eq!(said.status.trim(), status.trim(), "{rule}");
        assert_eq!(log, if held { vec!["status"] } else { vec!["status", add] }, "{rule}");
        assert!(!said.inactive);
    }
    // Several rules, one run: each its own.
    let ufw = ShUfw::new(&sh, Some(&ufw_status_with(PERSONS_RULES[5].0)));
    let (ran, log) = ufw.run(UFW_OPEN, &["tcp", "8080", "tcp", "50100:50199", "udp", "53"]);
    let said = UfwSaid::read(&ran.out);
    assert_eq!((said.held, said.added.iter().map(|(n, _)| *n).collect::<Vec<_>>()), (vec![1], vec![2, 3]));
    assert_eq!(log.len(), 3, "{log:?}");
    assert_eq!(ufw_added(&said.added[0].1), Some(Half::Both));
    // Off: nothing is added.
    for status in ["Status: inactive\n", "  Status: inactive  \n"] {
        let ufw = ShUfw::new(&sh, Some(status));
        let (ran, log) = ufw.run(UFW_OPEN, &["tcp", "8080"]);
        assert!(UfwSaid::read(&ran.out).inactive && ufw_inactive(status), "{status:?}");
        assert_eq!(log, ["status"]);
    }
    // ufw can't list: nothing is added, and the run fails.
    let ufw = ShUfw::new(&sh, None);
    let (ran, log) = ufw.run(UFW_OPEN, &["tcp", "8080"]);
    assert_ne!(ran.code, Some(0));
    assert_eq!(log, ["status"]);
    // Cleaning up: a pending rule only as ufw shows it with Shellglow's comment.
    for (status, deleted) in pending_cases() {
        let ufw = ShUfw::new(&sh, Some(&status));
        let (ran, log) =
            ufw.run(UFW_CLEAN, &["open", "::/0", "udp", "8069", "pending", "any", "tcp", "8080"]);
        assert_eq!(ran.code, Some(0), "{}", ran.err);
        let mut want = vec!["status".to_string()];
        want.push(ufw_delete_args(&openings(ServerKind::Tftp, 8069)[0], Half::V6).join(" "));
        want.extend(deleted.map(|h| ufw_delete_args(&http, h).join(" ")));
        assert_eq!(log, want, "{status}");
    }
    // Off, or the list can't be read: what is pending stays, what is Shellglow's goes.
    for status in [Some("Status: inactive\n"), None] {
        let ufw = ShUfw::new(&sh, status);
        let (ran, log) = ufw.run(UFW_CLEAN, &["open", "any", "tcp", "8022", "pending", "any", "tcp", "8080"]);
        assert_eq!(ran.code, Some(0));
        assert_eq!(ran.out.contains("shellglow-ufw inactive"), status.is_some());
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log[1].starts_with("delete allow proto tcp from any to any port 8022"), "{log:?}");
    }
    // A list ufw printed but then failed on isn't trusted: nothing pending is deleted.
    let ufw = ShUfw::new(&sh, Some(UFW_STATUS));
    std::fs::write(ufw.dir.join("fails"), "").unwrap();
    let (ran, log) = ufw.run(UFW_CLEAN, &["pending", "any", "tcp", "8080"]);
    assert_eq!((ran.code, log), (Some(0), vec!["status".to_string()]));
    let (ran, log) = ufw.run(UFW_OPEN, &["tcp", "8080"]);
    assert_ne!(ran.code, Some(0));
    assert_eq!(log.len(), 2, "only listed again: {log:?}");
    // Nothing pending: ufw's list isn't read.
    let ufw = ShUfw::new(&sh, Some(UFW_STATUS));
    let (_, log) = ufw.run(UFW_CLEAN, &["open", "any", "tcp", "8022"]);
    assert_eq!(log.len(), 1);
    // Words that aren't a port, a protocol or an address are refused before ufw is asked anything more.
    for words in
        [["tcp", "8080;reboot"], ["tcp", "$(reboot)"], ["tcp x", "8080"], ["sctp", "8080"], ["tcp", ""]]
    {
        let ufw = ShUfw::new(&sh, Some(ACTIVE));
        let (ran, log) = ufw.run(UFW_OPEN, &words);
        assert_ne!(ran.code, Some(0), "{words:?}");
        assert_eq!(log, ["status"], "{words:?}");
        let ufw = ShUfw::new(&sh, Some(ACTIVE));
        let (ran, log) = ufw.run(UFW_CLEAN, &["open", "any", words[0], words[1]]);
        assert_ne!(ran.code, Some(0), "{words:?}");
        assert!(log.is_empty(), "{words:?}");
    }
    for any in ["0.0.0.0/8", "any;x", ""] {
        let ufw = ShUfw::new(&sh, Some(ACTIVE));
        let (ran, log) = ufw.run(UFW_CLEAN, &["open", any, "tcp", "8080"]);
        assert!(ran.code != Some(0) && log.is_empty(), "{any:?}");
    }
    // The scripts write Shellglow's comment exactly, and hold no path.
    for script in [UFW_OPEN, UFW_CLEAN] {
        assert!(script.contains(&format!("comment {UFW_COMMENT}")) && !script.contains("/usr/"));
    }
}

#[test]
fn a_named_pipe_is_never_opened_as_a_ruleset() {
    let dir = ledger_path().parent().unwrap().to_path_buf();
    // Text that isn't UTF-8 may be a ruleset all the same: it counts as maybe, never as no file.
    let odd = dir.join("odd.nft");
    std::fs::write(&odd, [0xff, 0xfe, b'x']).unwrap();
    assert_ne!(SystemRunner.read(&odd).unwrap_err().kind(), std::io::ErrorKind::NotFound);
    #[cfg(unix)]
    {
        let fifo = dir.join("fifo.nft");
        if Command::new("mkfifo").arg(&fifo).status().is_ok_and(|s| s.success()) {
            let (tx, rx) = std::sync::mpsc::channel();
            let path = fifo.clone();
            std::thread::spawn(move || {
                let _ = tx.send(SystemRunner.read(&path).map_err(|e| e.kind()));
            });
            // Opening it would wait for a writer that never comes.
            let read =
                rx.recv_timeout(std::time::Duration::from_secs(5)).expect("a FIFO is read without waiting");
            assert!(matches!(read, Err(k) if k != std::io::ErrorKind::NotFound), "{read:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Audit ----

#[test]
fn a_ufw_delete_that_fails_keeps_its_rule_held_and_written_down() {
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n"), Some("Rule added\n")])));
    assert_eq!(k.open_for(ServerKind::Ftp, 2121), Ok(Reach::Opened));
    // The first rule deleted, the second refused.
    fake.answer(Ok(said(1, "Rule deleted\nshellglow-ufw rule 1 gone\nERROR: Couldn't update rules\n", "")));
    assert_eq!(k.close_all(), Err(Trouble::Failed));
    assert_eq!(k.known(), 1, "still known");
    let left = std::fs::read_to_string(&ledger).unwrap();
    assert!(left.contains("open ftp tcp 50100 50199\n") && !left.contains("2121"), "{left}");
    // Asked again, only what is left is deleted.
    fake.forget_calls();
    assert_eq!(k.close_all(), Ok(()));
    assert_eq!(ufw_words(&fake.calls()[0]).1, ["open", "any", "tcp", "50100:50199"]);
    assert!(!ledger.exists() && !k.is_open(ServerKind::Ftp));
    // A rule gone already (deleted by hand) counts as closed.
    let fake = ufw();
    let (k, ledger) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\n")])));
    k.open_for(ServerKind::Http, 8080).unwrap();
    fake.answer(Ok(said(0, "Could not delete non-existent rule\nshellglow-ufw rule 1 gone\n", "")));
    assert_eq!(k.close_all(), Ok(()));
    assert!(!ledger.exists() && !k.is_open(ServerKind::Http));
    assert_eq!(ufw_gone("shellglow-ufw rule 2 gone\nshellglow-ufw rule x gone\nrule 3 gone\n"), [2]);
}

#[test]
fn the_ufw_clean_up_tells_a_rule_gone_already_from_a_failed_delete_in_a_real_shell() {
    let Some(sh) = real_sh() else {
        eprintln!("no POSIX shell here; skipped");
        return;
    };
    let words = ["open", "any", "tcp", "8022", "pending", "any", "tcp", "8080"];
    // Deleted: each is gone.
    let ufw = ShUfw::new(&sh, Some(UFW_STATUS));
    let (ran, log) = ufw.run(UFW_CLEAN, &words);
    assert_eq!(ran.code, Some(0), "{}", ran.err);
    assert_eq!(ufw_gone(&ran.out), [1, 2]);
    assert_eq!(log.len(), 3, "{log:?}");
    // Gone already: as good as deleted.
    let ufw = ShUfw::new(&sh, Some(UFW_STATUS));
    std::fs::write(ufw.dir.join("delete"), "Could not delete non-existent rule\n").unwrap();
    let (ran, _) = ufw.run(UFW_CLEAN, &words);
    assert_eq!((ran.code, ufw_gone(&ran.out)), (Some(0), vec![1, 2]), "{}", ran.out);
    // Any other failure: every delete is still tried, none is gone, and the script fails.
    let ufw = ShUfw::new(&sh, Some(UFW_STATUS));
    std::fs::write(ufw.dir.join("delete"), "ERROR: Couldn't update rules\n").unwrap();
    let (ran, log) = ufw.run(UFW_CLEAN, &words);
    assert_eq!(ran.code, Some(1), "{}", ran.out);
    assert!(ufw_gone(&ran.out).is_empty(), "{}", ran.out);
    assert_eq!(log.len(), 3, "{log:?}");
    // A pending rule ufw doesn't show as Shellglow's is gone without a delete.
    let ufw = ShUfw::new(&sh, Some(ACTIVE));
    std::fs::write(ufw.dir.join("delete"), "ERROR\n").unwrap();
    let (ran, log) = ufw.run(UFW_CLEAN, &["pending", "any", "tcp", "8080"]);
    assert_eq!((ran.code, ufw_gone(&ran.out), log.len()), (Some(0), vec![1], 1));
}

#[test]
fn without_this_program_s_path_windows_firewall_is_only_named() {
    let fake = Arc::new(Fake::default());
    let ledger = ledger_path();
    let k = Keeper::new(fake.clone(), Os::Windows, PathBuf::new(), ledger.clone());
    assert_eq!(k.system(), System::Unmanaged);
    assert_eq!(k.open_for(ServerKind::Http, 8080), Ok(Reach::Unmanaged));
    assert_eq!(k.check(), None);
    assert_eq!(k.remove_wide(), Err(Trouble::Failed));
    // What an earlier run left can't be found without the path: it stays written down.
    std::fs::write(&ledger, "shellglow-firewall 1\nsystem windows\nopen http tcp 8080 8080\n").unwrap();
    assert_eq!(k.clean_leftovers(), Err(Trouble::Failed));
    assert!(ledger.exists());
    assert!(fake.calls().is_empty());
}

#[test]
fn a_change_that_hangs_is_given_up() {
    let Some(sh) = real_sh() else {
        eprintln!("no POSIX shell here; skipped");
        return;
    };
    let mut c = Command::new(&sh);
    c.args(["-c", "cat; echo done >&2"]);
    let ran = run_within(c, Some("batch\n"), std::time::Duration::from_secs(30)).unwrap();
    assert_eq!((ran.code, ran.out.as_str(), ran.err.trim()), (Some(0), "batch\n", "done"));
    let mut c = Command::new(&sh);
    c.args(["-c", "sleep 30"]);
    let started = std::time::Instant::now();
    let e = run_within(c, None, std::time::Duration::from_millis(300)).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    // An administrator's child cannot safely be abandoned: wait until the change is known complete.
    let mut c = Command::new(&sh);
    c.args(["-c", "sleep 0.1; echo complete"]).env(WAIT_FOR_ADMIN, "1");
    assert_eq!(run_within(c, None, std::time::Duration::ZERO).unwrap().out.trim(), "complete");
}

// ---- Who owns what is open: leases, and the stretches of time they belong to ----

#[test]
fn a_rule_stays_until_the_last_lease_on_it_is_given_back() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    let http = k.lease(ServerKind::Http, 8080);
    let tftp = k.lease(ServerKind::Tftp, 69);
    // Other computers may no longer connect: the servers stop, and their leases wait to be given back.
    k.turn_away();
    assert!(!k.honours(http) && !k.honours(tftp));
    // They are let connect again before that. HTTP starts again on its port, where the rule still is (nothing is
    // asked), and DNS for the first time: both in the new stretch of time, with leases of their own.
    fake.forget_calls();
    let again = k.lease(ServerKind::Http, 8080);
    assert!(fake.calls().is_empty());
    let dns = k.lease(ServerKind::Dns, 53);
    assert!(k.honours(again) && k.honours(dns));
    fake.forget_calls();
    assert_eq!(k.release(&[http, tftp]), Ok(()));
    // Only the rule no lease claims goes; the Public networks' one stays with the others.
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let inner = inner_of(&calls[0]);
    assert!(inner.contains("-in @('Shellglow servers: TFTP UDP 69') })"), "{inner}");
    assert!(
        !inner.contains("Public networks") && !inner.contains("HTTP") && !inner.contains("DNS"),
        "{inner}"
    );
    assert!(k.is_open(ServerKind::Http) && k.is_open(ServerKind::Dns) && !k.holds(ServerKind::Tftp));
    // What is still open stays written down, for after a crash.
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        written.contains("open http tcp 8080 8080") && written.contains("open dns udp 53 53"),
        "{written}"
    );
    assert!(!written.contains("tftp") && written.contains("\npublic\n"), "{written}");
    // Given back twice asks nothing.
    fake.forget_calls();
    assert_eq!(k.release(&[http, tftp]), Ok(()));
    assert!(fake.calls().is_empty());
    // The last leases take all of it, the Public networks' rule with the last.
    assert_eq!(k.release(&[again, dns]), Ok(()));
    let inner = inner_of(&fake.calls()[0]);
    assert!(inner.contains("'Shellglow servers: Public networks'"), "{inner}");
    assert!(!k.holds(ServerKind::Http) && !k.holds(ServerKind::Dns) && !ledger.exists());
}

#[test]
fn a_port_taken_over_by_a_server_of_another_kind_keeps_its_rule() {
    // firewalld: the port is one thing in the firewall, whatever server it is for.
    let fake = firewalld();
    let (k, ledger) = keeper(Os::Linux, &fake);
    let http = k.lease(ServerKind::Http, 8080);
    // HTTP stops, and the speed test starts on its port before HTTP's lease is given back: nothing is asked, and
    // firewalld is never told to add a port it would report as there already.
    fake.forget_calls();
    let speed = k.open(ServerKind::Iperf, 8080, k.epoch()).unwrap();
    assert_eq!(speed.reach, Reach::Opened);
    assert!(fake.calls().is_empty());
    assert_eq!(k.release(&[http]), Ok(()));
    assert!(fake.calls().is_empty(), "the port the speed test needs was closed under it");
    assert!(k.is_open(ServerKind::Iperf) && !k.holds(ServerKind::Http) && ledger.exists());
    // Still Shellglow's own: it goes with the last server on it.
    assert_eq!(k.release(&[speed.lease]), Ok(()));
    assert_eq!(fake.calls()[0].args, ["/usr/bin/firewall-cmd", "--remove-port=8080/tcp"]);
    assert!(!k.holds(ServerKind::Iperf) && !ledger.exists());

    // A port the person had open already is shared the same way, and never Shellglow's to close.
    let fake = firewalld();
    let (k, _) = keeper(Os::Linux, &fake);
    fake.answer(Ok(said(0, "success\n", "Warning: ALREADY_ENABLED: '8080:tcp' already in 'public'\n")));
    let http = k.lease(ServerKind::Http, 8080);
    let speed = k.lease(ServerKind::Iperf, 8080);
    fake.forget_calls();
    assert_eq!(k.release(&[http]), Ok(()));
    assert!(k.is_open(ServerKind::Iperf));
    assert_eq!(k.release(&[speed]), Ok(()));
    assert!(fake.calls().is_empty());

    // ufw: its list is read for the port only once, so the second server never finds Shellglow's own rule there
    // and takes it for the person's.
    let fake = ufw();
    let (k, _) = keeper(Os::Linux, &fake);
    fake.answer(Ok(ufw_opened(ACTIVE, &[Some("Rule added\nRule added (v6)\n")])));
    let http = k.lease(ServerKind::Http, 8080);
    fake.forget_calls();
    let speed = k.lease(ServerKind::Iperf, 8080);
    assert_eq!(k.release(&[http]), Ok(()));
    assert!(fake.calls().is_empty() && k.is_open(ServerKind::Iperf));
    assert_eq!(k.release(&[speed]), Ok(()));
    assert_eq!(fake.calls().len(), 1, "Shellglow's rule goes with the last server on the port");

    // Windows: the rule keeps the name of the server it was made for while another uses it.
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    let http = k.lease(ServerKind::Http, 8080);
    let speed = k.lease(ServerKind::Iperf, 8080);
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(k.release(&[http]), Ok(()));
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(k.release(&[speed]), Ok(()));
    let inner = inner_of(&fake.calls()[1]);
    let names = "-in @('Shellglow servers: HTTP TCP 8080','Shellglow servers: Public networks')";
    assert!(inner.contains(names), "{inner}");
}

#[test]
fn a_start_that_fails_gives_back_only_its_own_lease() {
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    // HTTP listens on 8080. A second HTTP start asks for 8081 and then can't listen there.
    let running = k.lease(ServerKind::Http, 8080);
    let failed = k.lease(ServerKind::Http, 8081);
    fake.forget_calls();
    assert_eq!(k.release(&[failed]), Ok(()));
    let inner = inner_of(&fake.calls()[0]);
    assert!(inner.contains("-in @('Shellglow servers: HTTP TCP 8081') })"), "{inner}");
    assert!(!inner.contains("8080") && !inner.contains("Public networks"), "{inner}");
    assert!(k.honours(running) && k.is_open(ServerKind::Http));
    // The same when both starts asked for the same port: the rule has two claims, and stays for the other.
    let other = k.lease(ServerKind::Http, 8080);
    fake.forget_calls();
    assert_eq!(k.release(&[other]), Ok(()));
    assert!(fake.calls().is_empty() && k.is_open(ServerKind::Http));
}

#[test]
fn a_start_from_before_others_were_turned_away_gets_no_way_in() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    let before = k.epoch();
    // Turned off, and on again before the start gets to the firewall.
    k.turn_away();
    assert!(!k.is_current(before));
    assert_eq!(k.open(ServerKind::Http, 8080, before), Err(Refused::TurnedAway));
    assert!(fake.calls().is_empty() && !k.holds(ServerKind::Http) && !ledger.exists());
    // A start asked for since then is in the new stretch of time, and keeps what it opens.
    let fresh = k.open(ServerKind::Http, 8080, k.epoch()).unwrap();
    assert!(k.honours(fresh.lease) && k.is_open(ServerKind::Http));
    // A lease from before is no longer honoured, whatever the switch says by now: its server stops and gives it
    // back, and the rule stays for the other.
    let fake = Arc::new(Fake::default());
    let (k, _) = keeper(Os::Windows, &fake);
    let old = k.lease(ServerKind::Http, 8080);
    k.turn_away();
    let fresh = k.lease(ServerKind::Http, 8080);
    assert!(!k.honours(old) && k.honours(fresh));
    fake.forget_calls();
    assert_eq!(k.release(&[old]), Ok(()));
    assert!(fake.calls().is_empty() && k.is_open(ServerKind::Http));
}

/// Does something once, while the firewall's first question waits for its answer.
struct Meanwhile {
    inner: Arc<Fake>,
    then: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Runner for Meanwhile {
    fn run(&self, command: Command, input: Option<&str>) -> std::io::Result<Ran> {
        if let Some(then) = self.then.lock().unwrap().take() {
            then();
        }
        self.inner.run(command, input)
    }
    fn read(&self, path: &Path) -> std::io::Result<String> {
        self.inner.read(path)
    }
    fn exists(&self, path: &Path) -> bool {
        self.inner.exists(path)
    }
}

/// A Windows keeper that does `then` (given the keeper) while its first question waits.
fn keeper_meanwhile(then: fn(&Keeper)) -> (Arc<Keeper>, Arc<Fake>, PathBuf) {
    let fake = Arc::new(Fake::default());
    let runner = Arc::new(Meanwhile { inner: fake.clone(), then: Mutex::default() });
    let ledger = ledger_path();
    let k =
        Arc::new(Keeper::new(runner.clone(), Os::Windows, r"C:\Apps\shellglow.exe".into(), ledger.clone()));
    let again = k.clone();
    *runner.then.lock().unwrap() = Some(Box::new(move || then(&again)));
    (k, fake, ledger)
}

#[test]
fn a_start_turned_away_while_the_firewall_was_asked_leaves_nothing_behind() {
    // "Let other computers connect" goes off while Windows' question waits for its answer.
    let (k, fake, ledger) = keeper_meanwhile(Keeper::turn_away);
    assert_eq!(k.open(ServerKind::Http, 8080, k.epoch()), Err(Refused::TurnedAway));
    // The rule was made, with no claim on it: it is written down, and no server counts as reachable through it.
    assert!(!k.holds(ServerKind::Http) && ledger.exists());
    // The close that follows the turning away waits its turn behind that change, and takes it, with the Public
    // networks' rule: one question.
    fake.forget_calls();
    assert_eq!(k.release(&[]), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let names = "-in @('Shellglow servers: HTTP TCP 8080','Shellglow servers: Public networks')";
    assert!(inner_of(&calls[0]).contains(names));
    assert!(!ledger.exists());
}

#[test]
fn turning_others_away_leaves_a_server_that_still_listens_its_rules() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    // HTTP has started, and its handle isn't in anyone's list yet; TFTP is being stopped on its own, and still
    // listens. FTP is in the list.
    let unlisted = k.lease(ServerKind::Http, 8080);
    let stopping = k.lease(ServerKind::Tftp, 69);
    let listed = k.lease(ServerKind::Ftp, 21);
    fake.forget_calls();
    // Off: the listed server stops, and only its lease is given back.
    k.turn_away();
    assert_eq!(k.release(&[listed]), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let inner = inner_of(&calls[0]);
    // The two that may still listen keep their rules, and the rule that keeps Public networks out of them.
    assert!(inner.contains("'Shellglow servers: FTP TCP 21','Shellglow servers: FTP TCP 50100-50199') })"));
    assert!(
        !inner.contains("Public networks") && !inner.contains("HTTP") && !inner.contains("TFTP"),
        "{inner}"
    );
    assert!(k.holds(ServerKind::Http) && k.holds(ServerKind::Tftp) && ledger.exists());
    // Neither lease is honoured any more: each server stops, and gives its own back.
    assert!(!k.honours(unlisted) && !k.honours(stopping));
    assert_eq!(k.release(&[stopping]), Ok(()));
    assert!(!inner_of(&fake.calls()[1]).contains("Public networks"));
    assert_eq!(k.release(&[unlisted]), Ok(()));
    assert!(inner_of(&fake.calls()[2]).contains("'Shellglow servers: Public networks'"));
    assert!(!ledger.exists());
}

#[test]
fn quitting_closes_what_was_opened_late_too_and_opens_nothing_more() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    let asked_before = k.epoch();
    // A start whose handle never reached anyone's list has its rule already.
    let _late = k.lease(ServerKind::Http, 8080);
    k.quit();
    // A start asked for before quitting, which gets to the firewall only now: nothing is asked.
    fake.forget_calls();
    assert_eq!(k.open(ServerKind::Tftp, 69, asked_before), Err(Refused::TurnedAway));
    assert_eq!(k.open(ServerKind::Tftp, 69, k.epoch()), Err(Refused::TurnedAway));
    assert!(fake.calls().is_empty());
    // Everything goes, whoever has a lease on it.
    assert_eq!(k.close_all(), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let names = "-in @('Shellglow servers: HTTP TCP 8080','Shellglow servers: Public networks')";
    assert!(inner_of(&calls[0]).contains(names));
    assert!(!k.holds(ServerKind::Http) && !ledger.exists());

    // Quit while a start's question waits for its answer: the close waits for it, and takes what it made.
    let (k, fake, ledger) = keeper_meanwhile(Keeper::quit);
    assert_eq!(k.open(ServerKind::Http, 8080, k.epoch()), Err(Refused::TurnedAway));
    assert!(ledger.exists());
    fake.forget_calls();
    assert_eq!(k.close_all(), Ok(()));
    assert!(inner_of(&fake.calls()[0]).contains(names));
    assert!(!ledger.exists());
}

// ---- What is written down for after a crash ----

#[test]
fn everything_windows_is_asked_for_is_read_before_anything_is_changed() {
    let s = open_script(Path::new(r"C:\x.exe"), &openings(ServerKind::Ftp, 21));
    let first_change = ["New-NetFirewallRule", "Set-NetFirewallRule", "Remove-NetFirewallRule"]
        .iter()
        .filter_map(|c| s.find(c))
        .min()
        .unwrap();
    let last_read = s.rfind("Get-NetFirewall").unwrap();
    assert!(last_read < first_change, "{s}");
    // Every filter the script asks for is asked for by then.
    for read in [
        "Get-NetFirewallPortFilter",
        "Get-NetFirewallAddressFilter",
        "Get-NetFirewallInterfaceTypeFilter",
        "Get-NetFirewallInterfaceFilter",
        "Get-NetFirewallServiceFilter",
        "Get-NetFirewallSecurityFilter",
    ] {
        assert!(s.contains(read), "{read}");
    }
}

/// The whole administrator's script on Windows' own PowerShell, where reading a rule's ports fails: what it did
/// before that, and how it ended.
#[cfg(windows)]
#[test]
fn a_reading_that_fails_ends_the_script_before_the_public_networks_rule_is_made() {
    let program = Path::new(r"C:\x.exe");
    let script = format!(
        "$rules = @([pscustomobject]@{{ DisplayName = 'cancel'; Group = ''; Enabled = 'True'; \
         Direction = 'Inbound'; Action = 'Block'; Profile = 'Private' }}); \
         function Get-NetFirewallApplicationFilter {{ $rules | ForEach-Object {{ [pscustomobject]@{{ \
         Program = 'C:\\x.exe'; Rule = $_ }} }} }}; \
         function Get-NetFirewallRule {{ process {{ $_.Rule }} }}; \
         function Get-NetFirewallPortFilter {{ process {{ throw 'the firewall service did not answer' }} }}; \
         function Get-NetFirewallAddressFilter {{ process {{ [pscustomobject]@{{ RemoteAddress = 'Any' }} }} }}; \
         function Get-NetFirewallInterfaceTypeFilter {{ process {{ [pscustomobject]@{{ InterfaceType = 'Any' }} }} }}; \
         function Remove-NetFirewallRule {{ process {{ [Console]::WriteLine('removed') }} }}; \
         function Set-NetFirewallRule {{ process {{ [Console]::WriteLine('set') }} }}; \
         function New-NetFirewallRule {{ param($DisplayName) [Console]::WriteLine(\"new $DisplayName\") }}; {}",
        open_script(program, &openings(ServerKind::Http, 8080))
    );
    let out = powershell(&script, program).output().unwrap();
    assert_ne!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "", "nothing was changed");
}

#[test]
fn a_windows_change_that_failed_part_way_stays_written_down_until_it_is_closed() {
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    *fake.watch.lock().unwrap() = Some(ledger.clone());
    // The administrator's script ran, and failed somewhere: the Public networks' rule, or the port's, may be there.
    fake.answer(Ok(said(1, "", "")));
    assert_eq!(k.open(ServerKind::Http, 8080, k.epoch()), Err(Refused::Trouble(Trouble::Failed)));
    // Both were written down before Windows was asked, and still are: nothing counts as open.
    let seen = fake.calls()[0].seen.clone().unwrap();
    assert!(seen.contains("\npublic\n") && seen.contains("open http tcp 8080 8080\n"), "{seen}");
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(written.contains("\npublic\n") && written.contains("open http tcp 8080 8080\n"), "{written}");
    assert!(!k.holds(ServerKind::Http));
    // Another server starts and stops: its close takes away what may have been left, in the same question.
    let tftp = k.lease(ServerKind::Tftp, 69);
    fake.forget_calls();
    assert_eq!(k.release(&[tftp]), Ok(()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    let names = "-in @('Shellglow servers: TFTP UDP 69','Shellglow servers: HTTP TCP 8080',\
                 'Shellglow servers: Public networks')";
    assert!(inner_of(&calls[0]).contains(names), "{}", inner_of(&calls[0]));
    assert!(!ledger.exists());

    // With no other server, quitting asks: it stays written down for the next start when the answer is No.
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    fake.answer(Ok(said(1, "", "")));
    assert!(k.open(ServerKind::Http, 8080, k.epoch()).is_err());
    fake.answer(Ok(said(2, "", "")));
    assert_eq!(k.close_all(), Err(Trouble::SaidNo));
    assert!(ledger.exists());
    assert_eq!(k.close_all(), Ok(()));
    assert!(!ledger.exists());
    // Tried again and made, it is a rule like any other, no longer in doubt.
    fake.answer(Ok(said(1, "", "")));
    assert!(k.open(ServerKind::Http, 8080, k.epoch()).is_err());
    let http = k.lease(ServerKind::Http, 8080);
    fake.forget_calls();
    assert_eq!(k.release(&[http]), Ok(()));
    assert_eq!(fake.calls().len(), 1);
    assert!(!ledger.exists());
}

#[test]
fn what_firewalld_had_open_before_a_restart_is_not_written_down_as_this_start_s() {
    for before in ["boot 1111\n", ""] {
        let fake = Arc::new(Fake::with(
            &["/usr/bin/firewall-cmd", "/usr/bin/pkexec"],
            &[(BOOT_ID, "0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1")],
        ));
        let (k, ledger) = keeper(Os::Linux, &fake);
        std::fs::write(
            &ledger,
            format!("shellglow-firewall 1\nsystem firewalld\n{before}open http tcp 8080 8080\n"),
        )
        .unwrap();
        // A server starts before the clean-up at start has its turn.
        fake.answer(Ok(said(0, "running\n", "")));
        k.lease(ServerKind::Tftp, 69);
        let written = std::fs::read_to_string(&ledger).unwrap();
        assert!(written.contains("open tftp udp 69 69\n") && !written.contains("http"), "{written}");
    }
}

#[test]
fn what_an_earlier_run_left_stays_written_down_when_this_run_opens_first() {
    // Windows: the clean-up at start was answered No, and then a server starts.
    let fake = Arc::new(Fake::default());
    let (k, ledger) = keeper(Os::Windows, &fake);
    std::fs::write(&ledger, "shellglow-firewall 1\nsystem windows\nopen http tcp 8080 8080\n").unwrap();
    fake.answer(Ok(said(2, "", "")));
    assert_eq!(k.clean_leftovers(), Err(Trouble::SaidNo));
    let tftp = k.lease(ServerKind::Tftp, 69);
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        written.contains("open http tcp 8080 8080\n") && written.contains("open tftp udp 69 69\n"),
        "{written}"
    );
    // It goes with this run's next close, in the same question.
    fake.forget_calls();
    assert_eq!(k.release(&[tftp]), Ok(()));
    let inner = inner_of(&fake.calls()[0]);
    assert!(
        inner.contains("'Shellglow servers: HTTP TCP 8080'") && inner.contains("Public networks"),
        "{inner}"
    );
    assert!(!ledger.exists());

    // firewalld: what that run left can't be told from the person's own once this run has asked for the port, so
    // it only stays written down, for the next start.
    let boot = "0c8a7c2e-2d4f-4a63-9b61-2d0a52c2a0f1";
    let fake = Arc::new(Fake::with(&["/usr/bin/firewall-cmd", "/usr/bin/pkexec"], &[(BOOT_ID, boot)]));
    let (k, ledger) = keeper(Os::Linux, &fake);
    std::fs::write(
        &ledger,
        format!("shellglow-firewall 1\nsystem firewalld\nboot {boot}\nopen http tcp 8080 8080\n"),
    )
    .unwrap();
    fake.answer(Ok(said(126, "", "")));
    assert_eq!(k.clean_leftovers(), Err(Trouble::SaidNo));
    fake.answer(Ok(said(0, "running\n", "")));
    let tftp = k.lease(ServerKind::Tftp, 6969);
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        written.contains("open http tcp 8080 8080\n") && written.contains("open tftp udp 6969 6969\n"),
        "{written}"
    );
    assert_eq!(k.release(&[tftp]), Ok(()));
    let written = std::fs::read_to_string(&ledger).unwrap();
    assert!(written.contains("open http tcp 8080 8080\n") && !written.contains("tftp"), "{written}");
}

// ---- Many orders of the same things ----

/// A firewall that does what it is told, for [`every_order_keeps_a_listener_its_rules_and_leaves_none_behind`]:
/// the names of Windows' rules, or firewalld's ports.
#[derive(Default)]
struct Pretend {
    there: Mutex<std::collections::BTreeSet<String>>,
}

impl Pretend {
    fn has(&self, what: &str) -> bool {
        self.there.lock().unwrap().iter().any(|n| n.ends_with(what))
    }
    fn is_empty(&self) -> bool {
        self.there.lock().unwrap().is_empty()
    }
}

impl Runner for Pretend {
    fn run(&self, command: Command, _: Option<&str>) -> std::io::Result<Ran> {
        let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let mut there = self.there.lock().unwrap();
        if args.iter().any(|a| a == "--state") {
            return Ok(said(0, "running\n", ""));
        }
        if args.iter().any(|a| a == "-EncodedCommand") {
            // Windows: every rule the script names, made or taken away.
            let (program, env) = (String::new(), Vec::new());
            let inner = inner_of(&Call { program, args, env, input: None, watched: false, seen: None });
            let named: Vec<String> = inner
                .split("'Shellglow servers: ")
                .skip(1)
                .filter_map(|rest| rest.split('\'').next())
                .map(|n| format!("Shellglow servers: {n}"))
                .collect();
            if inner.contains("-Action Allow") {
                there.extend(named);
            } else if inner.contains("-in @(") {
                there.retain(|n| !named.contains(n));
            } else {
                there.clear();
            }
            return Ok(said(0, "", ""));
        }
        for a in &args {
            if let Some(port) = a.strip_prefix("--add-port=") {
                there.insert(port.to_string());
            } else if let Some(port) = a.strip_prefix("--remove-port=") {
                there.remove(port);
            }
        }
        Ok(said(0, "success\n", ""))
    }
    fn read(&self, _: &Path) -> std::io::Result<String> {
        Err(std::io::ErrorKind::NotFound.into())
    }
    fn exists(&self, path: &Path) -> bool {
        path.ends_with("firewall-cmd") || path.ends_with("pkexec")
    }
}

/// Where one server of the model is, between being asked for and having given its lease back.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Idle,
    /// Asked for, in this stretch of time.
    Asked(Epoch),
    /// Elsewhere than Windows the server listens first, and the firewall is asked afterwards.
    ListeningFirst(Epoch),
    /// On Windows the rule comes first: it has its lease, and doesn't listen yet.
    Leased(Lease),
    /// It listens and has its lease; whoever started it hasn't looked at it yet.
    Started(Lease),
    /// In the list of running servers.
    Running(Lease),
    /// It no longer listens; its lease isn't given back yet.
    Stopped(Lease),
}

impl Stage {
    fn listens(self) -> bool {
        matches!(self, Self::ListeningFirst(_) | Self::Started(_) | Self::Running(_))
    }
}

/// A small generator of the same numbers each time: the orders tried are the same on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// Two servers of different kinds on one port, started, stopped, turned away and quit in many orders, one step at
/// a time as the keeper sees them. Whatever the order: a server that listens for others and was let run has its
/// rule (on Windows every server that listens has it, and the Public networks' rule); and once every lease is
/// given back nothing of Shellglow's is left in the firewall or written down.
#[test]
fn every_order_keeps_a_listener_its_rules_and_leaves_none_behind() {
    const PORT: u16 = 8080;
    let kinds = [ServerKind::Http, ServerKind::Iperf];
    for os in [Os::Windows, Os::Linux] {
        let (rule, public) = match os {
            Os::Windows => ("TCP 8080", "Public networks"),
            _ => ("8080/tcp", ""),
        };
        for seed in 1..=120u64 {
            let pretend = Arc::new(Pretend::default());
            let ledger = ledger_path();
            let k = Keeper::new(pretend.clone(), os, r"C:\Apps\shellglow.exe".into(), ledger.clone());
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut stages = [Stage::Idle; 2];
            // Whether other computers may connect, the leases of servers stopped together and not given back yet,
            // and how far quitting has got.
            let (mut on, mut waiting, mut quit, mut closed) = (true, Vec::<Vec<Lease>>::new(), false, false);
            let mut trail = Vec::new();
            for _ in 0..60 {
                let who = dice.roll(2);
                let step = dice.roll(8);
                trail.push((who, step));
                let stage = stages[who];
                match (step, stage) {
                    // One server moves on by one step.
                    (0..=3, Stage::Idle) if on && !quit => stages[who] = Stage::Asked(k.epoch()),
                    (0..=3, Stage::Asked(epoch)) if os == Os::Windows => {
                        stages[who] = match k.open(kinds[who], PORT, epoch) {
                            Ok(opened) => Stage::Leased(opened.lease),
                            Err(_) => Stage::Idle,
                        }
                    }
                    (0..=3, Stage::Asked(epoch)) => stages[who] = Stage::ListeningFirst(epoch),
                    (0..=3, Stage::ListeningFirst(epoch)) => {
                        let may = on && k.is_current(epoch);
                        stages[who] = match may.then(|| k.open(kinds[who], PORT, epoch)) {
                            Some(Ok(opened)) => Stage::Started(opened.lease),
                            _ => Stage::Idle,
                        }
                    }
                    (0..=3, Stage::Leased(lease)) => stages[who] = Stage::Started(lease),
                    // Whoever started it looks at it: it runs, or it stops and waits to give its lease back.
                    (0..=3, Stage::Started(lease)) => {
                        stages[who] =
                            if on && k.honours(lease) { Stage::Running(lease) } else { Stage::Stopped(lease) }
                    }
                    // Stopped on its own.
                    (4, Stage::Running(lease)) => stages[who] = Stage::Stopped(lease),
                    (0..=4, Stage::Stopped(lease)) => {
                        k.release(&[lease]).unwrap();
                        stages[who] = Stage::Idle;
                    }
                    // "Let other computers connect" goes off: the servers in the list stop, and their leases are
                    // given back together, later.
                    (5, _) if on && !quit => {
                        on = false;
                        k.turn_away();
                        let mut leases = Vec::new();
                        for s in &mut stages {
                            if let Stage::Running(lease) = *s {
                                leases.push(lease);
                                *s = Stage::Idle;
                            }
                        }
                        waiting.push(leases);
                    }
                    (5, _) if !quit => on = true,
                    (6, _) if !waiting.is_empty() => k.release(&waiting.remove(0)).unwrap(),
                    // Quit: the servers in the list stop, and then everything closes.
                    (7, _) if !quit && dice.roll(4) == 0 => {
                        quit = true;
                        k.quit();
                        for s in &mut stages {
                            if matches!(*s, Stage::Running(_)) {
                                *s = Stage::Idle;
                            }
                        }
                    }
                    (7, _) if quit && !closed => {
                        k.close_all().unwrap();
                        closed = true;
                    }
                    _ => {}
                }
                let said = || format!("{os:?} seed {seed}: {trail:?} {stages:?}");
                if closed {
                    // Shellglow is ending: nothing is left, and nothing more is ever opened.
                    assert!(pretend.is_empty() && !ledger.exists(), "{}", said());
                    continue;
                }
                for s in stages {
                    let needs_rule = matches!(s, Stage::Running(_)) || (os == Os::Windows && s.listens());
                    if needs_rule {
                        assert!(
                            pretend.has(rule) && pretend.has(public),
                            "a listener lost its rule. {}",
                            said()
                        );
                    }
                }
                let claims = stages
                    .iter()
                    .any(|s| !matches!(s, Stage::Idle | Stage::Asked(_) | Stage::ListeningFirst(_)))
                    || !waiting.iter().all(Vec::is_empty);
                if !claims && !quit {
                    assert!(pretend.is_empty(), "a rule outlived its last listener. {}", said());
                    assert!(!ledger.exists(), "{}", said());
                }
            }
            let _ = std::fs::remove_dir_all(ledger.parent().unwrap());
        }
    }
}
