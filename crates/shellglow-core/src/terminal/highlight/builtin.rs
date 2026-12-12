// SPDX-License-Identifier: GPL-3.0-only
//! The profiles Shellglow comes with (ADR 0054 §4), in the order they are offered. Their ids are kept in hosts'
//! options and in policy, so an id is never renamed or reused.
//!
//! The colours mean the same in every profile: red for what is broken, yellow for what needs a look, green for
//! what works, blue for notes and paths, magenta for addresses, cyan for the names of things, grey for times.
//!
//! The `regex` crate has no look-around. Where a match must not be part of something longer, the pattern first
//! takes the longer thing without a group (`0 errors`, `1.2.3.4.5`) and colours only group 1.

use super::Rule;

/// A profile that comes with Shellglow.
pub struct BuiltIn {
    /// Kept in hosts and policy: never changes.
    pub id: &'static str,
    /// What the window calls it, in English; the window translates it.
    pub name: &'static str,
    /// What it is for, in English; the window translates it.
    pub description: &'static str,
    rules: fn() -> Vec<Rule>,
}

impl BuiltIn {
    #[must_use]
    pub fn rules(&self) -> Vec<Rule> {
        // Whether capitals matter is the rule's own switch, so a person who looks at it sees it as it is.
        let plain = |r: Rule| match r.pattern.strip_prefix("(?i)") {
            Some(p) => Rule { pattern: p.into(), case_sensitive: false, ..r },
            None => r,
        };
        (self.rules)().into_iter().map(plain).collect()
    }
}

const RED: u8 = 9;
const GREEN: u8 = 10;
const YELLOW: u8 = 11;
const BLUE: u8 = 12;
const MAGENTA: u8 = 13;
const CYAN: u8 = 14;
const GREY: u8 = 8;
const TEAL: u8 = 6;

fn rule(name: &str, pattern: &str, color: u8) -> Rule {
    Rule::new(name, pattern, color)
}
/// A rule that colours only what its first group holds.
fn part(name: &str, pattern: &str, color: u8) -> Rule {
    Rule { group: 1, ..Rule::new(name, pattern, color) }
}

// ---- what several profiles share ----

const OCTET: &str = r"(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)";

fn ipv4() -> Rule {
    // Never part of a longer dotted number, such as an SNMP object's.
    let p = format!(
        r"\b\d+(?:\.\d+){{4,}}\b|\b({OCTET}(?:\.{OCTET}){{3}}(?::\d{{1,5}})?(?:/(?:3[0-2]|[12]?\d))?)\b"
    );
    part("ipv4", &p, MAGENTA)
}
fn ipv6() -> Rule {
    let h = "[0-9A-Fa-f]{1,4}";
    let p = format!(
        r"(?:^|[^\w:.])((?:::[Ff]{{4}}:{OCTET}(?:\.{OCTET}){{3}}|(?:{h}:){{7}}{h}|(?:{h}:){{1,7}}(?::{h}){{1,6}}|::{h}(?::{h}){{0,6}})\b(?:%[\w.-]+)?(?:/\d{{1,3}}\b)?|(?:{h}:){{1,7}}:(?:/\d{{1,3}}\b|\b{{end-half}})|::/0\b)"
    );
    part("ipv6", &p, MAGENTA)
}
fn mac() -> Rule {
    rule(
        "mac",
        r"\b(?:[0-9a-fA-F]{4}\.){2}[0-9a-fA-F]{4}\b|\b(?:[0-9a-fA-F]{4}-){2}[0-9a-fA-F]{4}\b|\b(?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}\b|\b(?:[0-9a-fA-F]{2}-){5}[0-9a-fA-F]{2}\b|\b[0-9a-fA-F]{6}-[0-9a-fA-F]{6}\b",
        MAGENTA,
    )
}
fn time() -> Rule {
    // Never the start of a MAC address.
    part(
        "time",
        r"\b[0-9a-fA-F]{2}(?::[0-9a-fA-F]{2}){5}\b|\b(\b\d{4}[-/]\d{2}[-/]\d{2}[T ]\d{2}:\d{2}(?::\d{2}(?:[.,]\d+)?)?(?:Z| ?[+-]\d{2}:?\d{2})?\b|\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) [ \d]\d \d{2}:\d{2}:\d{2}(?:\.\d+)?\b|\b\d{2}:\d{2}:\d{2}(?:[.,]\d+)?\b)\b",
        GREY,
    )
}
fn path() -> Rule {
    part("path", r#"(?:^|[\s"'=(\[:])(~(?:/[\w.+@-]+)+/?|\.{0,2}(?:/[\w.+@-]+){2,}/?)"#, BLUE)
}
fn flag() -> Rule {
    part("flag", r"(?:^|\s)(--?[A-Za-z][\w-]*)", CYAN)
}
fn uuid() -> Rule {
    rule("uuid", r"\b[0-9a-fA-F]{8}-(?:[0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}\b", TEAL)
}
/// Only a share that is nearly full: any other percentage is ordinary text.
fn nearly_full() -> Rule {
    part("nearly full", r"(?:^|[^\w.])((?:9\d(?:\.\d+)?|100(?:\.0+)?)%)", YELLOW)
}
fn size() -> Rule {
    rule("size", r"\b\d+(?:\.\d+)? ?(?:[KMGTP]i?B|bytes)\b", TEAL)
}
fn duration() -> Rule {
    rule("duration", r"\b(?:\d+h)?(?:\d+m)?\d+(?:\.\d+)?(?:ns|us|µs|ms|s)\b|\b\d+h\d+m\b", TEAL)
}
/// Status codes only where the text around them says they are ones.
fn http() -> Vec<Rule> {
    let before = r#"(?i)(?:\bHTTP/\d(?:\.\d)?"? |\b(?:status|status_code|code)"?[=:] ?"?)"#;
    vec![
        part("http 5xx", &format!(r"{before}(5\d\d)\b"), RED),
        part("http 4xx", &format!(r"{before}(4\d\d)\b"), YELLOW),
        part("http 2xx and 3xx", &format!(r"{before}([23]\d\d)\b"), GREEN),
    ]
}
/// The words every general profile begins with. `0 errors` is good news and `set up` says nothing.
fn words() -> Vec<Rule> {
    vec![
        part(
            "error",
            r"(?i)\b(?:0|no|without) (?:(?:input |output )?errors?|fail(?:ed|ures?)|critical)\b|\b(errors?|fail(?:ed|ures?)?|fatal|panic|denied|refused|critical|crit|emerg(?:ency)?|severe|unreachable)\b",
            RED,
        ),
        part(
            "warning",
            r"(?i)\b(?:0|no|without) warnings?\b|\b(warn(?:ing)?s?|deprecated|timeout|timed out)\b",
            YELLOW,
        ),
        part(
            "good",
            r"(?i)\bnot (?:ok|active|running|done|up|(?:complete )?successful(?:ly)?)\b|\bactive:|\b(?:back|clean|look|pick|set|sign|speed|start)(?:ed|ing|s)? up\b|\bup[ -]to\b|\b(ok|success(?:ful(?:ly)?)?|passed|done|active|running|up)\b",
            GREEN,
        ),
        rule("info", r"(?i)\b(info|notice|debug)\b", BLUE),
    ]
}
fn addresses() -> Vec<Rule> {
    vec![ipv6(), ipv4()]
}
fn join(parts: impl IntoIterator<Item = Vec<Rule>>) -> Vec<Rule> {
    parts.into_iter().flatten().collect()
}
fn general() -> Vec<Rule> {
    join([words(), addresses()])
}
fn down() -> Rule {
    part(
        "down",
        r"(?i)\bno shutdown\b|\b(administratively down|down|err-disabled|notconnect|not connected|shutdown)\b",
        RED,
    )
}
fn interface(pattern: &str) -> Rule {
    rule("interface", pattern, CYAN)
}
const CISCO_PORTS: &str = r"\b(?:(?:Two|Five|Ten|TwentyFive|Forty|Hundred)?Gig(?:abit)?E(?:thernet)?|FastEthernet|Ethernet|AppGigabitEthernet|Port-channel|Loopback|Tunnel|Vlan|Serial|Gi|Te|Tw|Twe|Fo|Hu|Fa|Eth|Et|Vl|Lo|Po|Tu|Se|nve|mgmt)\d+(?:/\d+)*(?:[.:]\d+)?\b";
const LINUX_PORTS: &str = r"\b(?:eth|eno|ens|wlan|bond|br|tun|tap|wg|docker|vmbr|virbr|team)\d+(?:[.:]\d+)?\b|\b(?:en|wl)p\d+s\d+(?:f\d+)?(?:np\d+)?\b|\bveth[0-9a-f]{6,}\b|\bbr-[0-9a-f]{12}\b";
/// What network systems that speak like Cisco's have in common: log codes by how bad they are, and neighbours.
fn cisco_like() -> Vec<Rule> {
    vec![
        rule("log code, bad", r"%[A-Z][A-Z0-9_-]*-[0-3]-[A-Z0-9_]+", RED),
        rule("log code, warning", r"%[A-Z][A-Z0-9_-]*-4-[A-Z0-9_]+", YELLOW),
        rule("log code", r"%[A-Z][A-Z0-9_-]*-[5-7]-[A-Z0-9_]+", BLUE),
        rule("command refused", r"^% ?(?:Invalid|Incomplete|Ambiguous|Unknown|Bad|Error)\b.*", RED),
        part(
            "counted errors",
            r"\b([1-9]\d* (?:input errors|output errors|CRC|collisions|runts|giants|output drops|late collision))\b",
            YELLOW,
        ),
        part(
            "neighbour down",
            r"\b(Idle(?: \(Admin\))?|Active|Connect|OpenSent|OpenConfirm|EXSTART|INIT)(?:/\S+)?\s*$",
            YELLOW,
        ),
        rule("neighbour up", r"\b(?:FULL|Established|Estab|connected)\b", GREEN),
    ]
}

// ---- the profiles ----

fn none() -> Vec<Rule> {
    Vec::new()
}
fn shell() -> Vec<Rule> {
    join([general(), vec![flag(), path()]])
}
fn network() -> Vec<Rule> {
    let ports =
        format!(r"{CISCO_PORTS}|\b(?:ge|xe|et|fe)-\d+/\d+/\d+(?:\.\d+)?\b|\bether\d+\b|{LINUX_PORTS}");
    join([general(), vec![down(), interface(&ports), mac()]])
}
fn log() -> Vec<Rule> {
    let mut r = vec![rule("err", r"\b(?:ERR|err)\b", RED)];
    r.extend(http());
    r.extend(general());
    r.extend([time(), uuid(), size(), duration()]);
    r
}
fn sql() -> Vec<Rule> {
    let words = r"(?i)\b(select|insert|update|delete|from|where|join|left|inner|group by|order by|create|drop|alter|table|values|and|or|null)\b";
    vec![rule("keyword", words, BLUE)]
}
fn linux() -> Vec<Rule> {
    join([
        vec![
            rule(
                "killed",
                r"(?i)\bout of memory\b|\boom-kill(?:er)?\b|\bsegfault\b|\bcall trace\b|\bI/O error\b",
                RED,
            ),
            rule(
                "not there",
                r"\bNo such file or directory\b|\bcommand not found\b|\bNo space left on device\b",
                RED,
            ),
            rule("sign-in refused", r"\b(?:Failed password|Invalid user|authentication failure)\b", RED),
            rule("sign-in", r"\bAccepted (?:publickey|password)\b|\bsession opened\b", GREEN),
            rule("link down", r"\bstate DOWN\b|\bNO-CARRIER\b|\bLink is Down\b", RED),
        ],
        general(),
        vec![time(), nearly_full(), interface(LINUX_PORTS), mac(), path()],
    ])
}
fn powershell() -> Vec<Rule> {
    join([
        vec![
            rule(
                "error record",
                r"\+ (?:CategoryInfo|FullyQualifiedErrorId)\b|\b\w+Exception\b|\bis not recognized as\b",
                RED,
            ),
            rule("warning stream", r"^WARNING:", YELLOW),
            rule("other stream", r"^(?:VERBOSE|DEBUG):", BLUE),
            part("stopped service", r"^(Stopped)\s", YELLOW),
            part("running service", r"^(Running)\s", GREEN),
        ],
        general(),
        vec![
            rule(
                "command",
                r"\b(?:Add|Clear|Connect|Copy|Disable|Enable|Enter|Exit|Export|Find|Format|Get|Import|Install|Invoke|Join|Measure|Move|New|Out|Read|Register|Remove|Rename|Reset|Resolve|Restart|Select|Set|Sort|Start|Stop|Test|Uninstall|Update|Wait|Where|Write)-[A-Z][A-Za-z0-9]+\b",
                CYAN,
            ),
            rule("variable", r"\$(?:env:)?[A-Za-z_]\w*", MAGENTA),
            rule("path", r#"\b[A-Za-z]:\\[^\s"'<>|:()]*|\bHK(?:LM|CU|CR|U):\\[^\s"']*"#, BLUE),
        ],
    ])
}
fn cisco_ios() -> Vec<Rule> {
    join([cisco_like(), general(), vec![down(), interface(CISCO_PORTS), mac(), time()]])
}
fn cisco_iosxe() -> Vec<Rule> {
    let mut r = vec![
        part(
            "switch lost",
            r"^\*?\s*\d+\s+(?:Active|Standby|Member)\s.*\b(Removed|V-Mismatch|Provisioned)\b",
            RED,
        ),
        part("switch ready", r"^\*?\s*\d+\s+(?:Active|Standby|Member)\s.*\b(Ready)\b", GREEN),
        rule("install state", r"\[R/\d\]: .*\b(?:failed|aborted)\b.*", RED),
    ];
    r.extend(cisco_ios());
    r
}
fn routeros() -> Vec<Rule> {
    join([
        vec![
            part("topics, bad", r"(?:^|\s)([a-z0-9,-]*\b(?:error|critical)\b[a-z0-9,-]*)(?:\s|$)", RED),
            part("topics, warning", r"(?:^|\s)([a-z0-9,-]*\bwarning\b[a-z0-9,-]*)(?:\s|$)", YELLOW),
            rule(
                "refused",
                r"^(?:bad command name|syntax error|expected end of command|no such item|input does not match)\b.*",
                RED,
            ),
            rule("link down", r"\blink down\b", RED),
            rule("link up", r"\blink up\b", GREEN),
            rule("turned off", r"\bdisabled=yes\b", YELLOW),
            rule("menu", r"^\[[^\]\s]+@[^\]]+\]", CYAN),
        ],
        general(),
        vec![
            interface(
                r"\b(?:ether|sfp-sfpplus|sfp|sfp28-|qsfp28-|qsfpplus|combo|wlan|wifi|bridge|vlan|bonding|pppoe-out|wireguard|l2tp-out|lte)\d+(?:-\d+)?\b",
            ),
            mac(),
            time(),
        ],
    ])
}
fn junos() -> Vec<Rule> {
    join([
        vec![
            rule("removed", r"^-\s.*", RED),
            rule("added", r"^\+\s.*", GREEN),
            rule("refused", r"^(?:syntax error|unknown command|error:|missing argument).*", RED),
            rule("committed", r"\b(?:commit complete|configuration check succeeds)\b", GREEN),
            part("neighbour up", r"\s(Establ|Full)\b", GREEN),
            part("neighbour down", r"\s(Idle|Active|Connect|OpenSent|OpenConfirm|ExStart)\s*$", YELLOW),
            rule("alarm", r"\b(?:Major|Minor)\b.*\b(?:alarm|Absent|Failed|Temperature)\b.*", YELLOW),
        ],
        general(),
        vec![
            down(),
            interface(
                r"\b(?:ge|xe|et|fe|mge|gr|st|lt)-\d+/\d+/\d+(?::\d+)?(?:\.\d+)?\b|\bae\d+(?:\.\d+)?\b|\birb(?:\.\d+)?\b|\blo0(?:\.\d+)?\b|\b(?:fxp|em|me|vme|st|reth)\d+(?:\.\d+)?\b",
            ),
            mac(),
            time(),
            part("inactive", r"^\s*(inactive:)", YELLOW),
        ],
    ])
}
fn fortios() -> Vec<Rule> {
    join([
        vec![
            part("blocked", r#"\baction="?(deny|blocked|block|dropped|server-rst|timeout)\b"#, RED),
            part("let through", r#"\baction="?(accept|allowed|pass|passthrough|close)\b"#, GREEN),
            part("level, bad", r#"\blevel="?(emergency|alert|critical|error)\b"#, RED),
            part("level, warning", r#"\blevel="?(warning)\b"#, YELLOW),
            rule("command refused", r"^Command fail\..*|^Unknown action \d+.*|^command parse error.*", RED),
            part("in sync", r"\b(in-sync)\b", GREEN),
            rule("out of sync", r"\bout-of-sync\b", RED),
        ],
        general(),
        vec![
            down(),
            interface(
                r"\b(?:port|wan|lan|dmz|internal|npu\d+_vlink|mgmt|ha|fortilink|x|s)\d+\b|\bssl\.root\b",
            ),
            mac(),
            time(),
        ],
    ])
}
fn eos() -> Vec<Rule> {
    join([
        vec![
            part(
                "mlag",
                r"^(?:state|negotiation status|peer-link status|local-int status)\s+:\s+(Active|Connected|Up)\b",
                GREEN,
            ),
            part(
                "mlag broken",
                r"^(?:state|negotiation status|peer-link status|local-int status|config-sanity)\s+:\s+(Inactive|Disabled|Down|inconsistent)\b",
                RED,
            ),
            rule("errdisabled", r"\berrdisabled\b", RED),
        ],
        cisco_like(),
        general(),
        vec![
            down(),
            interface(
                r"\b(?:Ethernet|Management|Port-Channel|Loopback|Tunnel|Vlan|Vxlan|Et|Ma|Po|Lo|Vl|Vx)\d+(?:/\d+)*(?:\.\d+)?\b",
            ),
            mac(),
            time(),
        ],
    ])
}
fn aruba() -> Vec<Rule> {
    join([
        vec![
            part("event, bad", r"^([ME])\s+\d{2}/\d{2}/\d{2}\s", RED),
            part("event, warning", r"^(W)\s+\d{2}/\d{2}/\d{2}\s", YELLOW),
            part("log, bad", r"\|(LOG_(?:EMERG|ALERT|CRIT|ERR))\|", RED),
            part("log, warning", r"\|(LOG_WARN)\|", YELLOW),
            rule("command refused", r"^Invalid input:.*|^% (?:Command incomplete|Unknown command).*", RED),
            part("port up", r"\|\s+(?:Yes|No)\s+(?:Yes|No)\s+(Up)\b", GREEN),
        ],
        general(),
        vec![
            down(),
            interface(r"\b(?:lag|vlan|loopback|tunnel|vsf|trk|Trk)\s?\d+\b|\b[1-9]/[1-9]\d?/[1-9]\d?\b"),
            mac(),
            time(),
        ],
    ])
}
fn opnsense() -> Vec<Rule> {
    join([
        vec![
            part("blocked", r"(?:,match,|\b)(block|reject)(?:,(?:in|out)|\s+(?:drop|return|in|out)\b)", RED),
            part("passed", r"(?:,match,|^)(pass)(?:,(?:in|out)|\s+(?:in|out|quick)\b)", GREEN),
            rule("gateway down", r"(?i)\bgateway\b.*\b(?:is down|alarm|delay|loss)\b", RED),
            part("link", r"\b(no carrier|link state changed to DOWN)\b", RED),
        ],
        general(),
        vec![
            down(),
            interface(
                r"\b(?:igb|igc|ix|ixl|em|re|vtnet|vmx|bge|cxl|mce|ovpns|ovpnc|wg|lagg|bridge|pppoe|gif|carp|lo)\d+(?:[._]vlan\d+|\.\d+)?\b|\bvlan0?\d+\b",
            ),
            mac(),
            time(),
        ],
    ])
}
fn proxmox() -> Vec<Rule> {
    join([
        vec![
            rule("task failed", r"\bTASK ERROR:.*|\bjob errors\b", RED),
            rule("task done", r"\bTASK OK\b|\bFinished Backup of VM \d+\b", GREEN),
            rule("no quorum", r"(?i)\bno quorum\b|\bQuorate:\s+No\b|\bActivity blocked\b", RED),
            part("quorum", r"\bQuorate:\s+(Yes)\b", GREEN),
            rule("ceph", r"\bHEALTH_ERR\b", RED),
            rule("ceph warning", r"\bHEALTH_WARN\b", YELLOW),
            rule("ceph well", r"\bHEALTH_OK\b", GREEN),
            rule("pool", r"\b(?:DEGRADED|FAULTED|UNAVAIL|SUSPENDED)\b", RED),
            part("pool well", r"\b(ONLINE)\b", GREEN),
            rule("stopped", r"\bstopped\b", YELLOW),
        ],
        general(),
        vec![
            rule(
                "guest",
                r"\b(?:VM|CT) \d{3,9}\b|\b(?:vm|base|subvol)-\d{3,9}-disk-\d+\b|\bUPID:[^\s]+",
                CYAN,
            ),
            interface(LINUX_PORTS),
            mac(),
            time(),
            nearly_full(),
            size(),
            path(),
        ],
    ])
}
fn docker() -> Vec<Rule> {
    join([
        vec![
            rule(
                "exited badly",
                r"\bExited \([1-9]\d*\)|\bRestarting \(\d+\)|\(unhealthy\)|\bOOMKilled\b",
                RED,
            ),
            rule("exited", r"\bExited \(0\)|\(Paused\)|\(health: starting\)", YELLOW),
            rule("healthy", r"\(healthy\)", GREEN),
            rule(
                "daemon",
                r"^(?:docker: )?Error response from daemon:|^ERROR: failed to (?:solve|build)\b",
                RED,
            ),
            rule("build step", r"^#\d+ \[[^\]]+\]|^Step \d+/\d+ :|^ ?=> (?:CACHED )?\[[^\]]+\]", CYAN),
            rule("cached", r"\bCACHED\b|\bUsing cache\b", GREY),
        ],
        general(),
        vec![
            rule("digest", r"\bsha256:[0-9a-f]{12,64}\b", TEAL),
            part("container", r"^([0-9a-f]{12})\s", TEAL),
            part("image", r"^[0-9a-f]{12}\s+([\w.-]+(?:[:/][\w./:-]+)?)\s", CYAN),
            time(),
            size(),
        ],
    ])
}
fn kubernetes() -> Vec<Rule> {
    join([
        vec![
            rule(
                "pod broken",
                r"\b(?:(?:Init:)?(?:CrashLoopBackOff|ImagePullBackOff|ErrImagePull|Error)|CreateContainer(?:Config)?Error|OOMKilled|Evicted|NotReady|FailedScheduling|FailedMount|Unhealthy|BackOff)\b",
                RED,
            ),
            rule(
                "pod waiting",
                r"\b(?:Pending|ContainerCreating|PodInitializing|Terminating|Unknown|SchedulingDisabled|Init:\d+/\d+)\b",
                YELLOW,
            ),
            rule("pod well", r"\b(?:Running|Completed|Succeeded|Bound|Ready)\b", GREEN),
            part("klog, bad", r"^([EF]\d{4} \d{2}:\d{2}:\d{2}\.\d+)", RED),
            part("klog, warning", r"^(W\d{4} \d{2}:\d{2}:\d{2}\.\d+)", YELLOW),
            rule("refused", r"^Error from server(?: \(\w+\))?:", RED),
            rule(
                "resource",
                r"\b(?:pod|deployment|service|node|configmap|secret|ingress|namespace|job|cronjob|daemonset|statefulset|replicaset|persistentvolumeclaim)(?:\.[a-z0-9.]+)?/[a-z0-9][a-z0-9.-]*",
                CYAN,
            ),
        ],
        general(),
        vec![time()],
    ])
}
fn systemd() -> Vec<Rule> {
    join([
        vec![
            rule(
                "failed",
                r"\bfailed \(Result: [\w-]+\)|\bcode=(?:killed|dumped)\b|\bstatus=[1-9]\d*(?:/[A-Z_-]+)?|\bFailed to start\b|\bFailed with result\b|\bDependency failed\b",
                RED,
            ),
            rule(
                "running",
                r"\bactive \((?:running|exited|listening|waiting|mounted)\)|\bstatus=0/SUCCESS\b",
                GREEN,
            ),
            rule(
                "not running",
                r"\binactive \(dead\)|\b(?:de)?activating(?: \([\w-]+\))?|\bmasked\b|\bstart request repeated too quickly\b",
                YELLOW,
            ),
            rule("started", r"\b(?:Started|Reached target|Finished)\b", GREEN),
        ],
        general(),
        vec![
            rule(
                "unit",
                r"\b[\w@:.\\-]+\.(?:service|socket|timer|mount|target|slice|scope|path|device)\b",
                CYAN,
            ),
            time(),
            path(),
        ],
    ])
}
/// A web server's access lines: the code after the request in quotes.
fn access() -> Vec<Rule> {
    vec![
        part("5xx", r#"" (5\d\d) (?:\d+|-)"#, RED),
        part("4xx", r#"" (4\d\d) (?:\d+|-)"#, YELLOW),
        part("2xx and 3xx", r#"" ([23]\d\d) (?:\d+|-)"#, GREEN),
        part("method", r#""(GET|HEAD|POST|PUT|DELETE|PATCH|OPTIONS|CONNECT|TRACE) "#, CYAN),
        part("access time", r"\[(\d{2}/[A-Z][a-z]{2}/\d{4}:\d{2}:\d{2}:\d{2} [+-]\d{4})\]", GREY),
    ]
}
fn nginx() -> Vec<Rule> {
    join([
        access(),
        vec![
            rule("level, bad", r"\[(?:emerg|alert|crit|error)\]", RED),
            rule("level, warning", r"\[warn\]", YELLOW),
            rule("level", r"\[(?:notice|info|debug)\]", BLUE),
            rule("upstream", r"\bupstream (?:timed out|prematurely closed)\b|\bno live upstreams\b", RED),
            rule("tested", r"\bsyntax is ok\b|\btest is successful\b", GREEN),
        ],
        general(),
        vec![time(), path()],
    ])
}
fn apache() -> Vec<Rule> {
    join([
        access(),
        vec![
            rule("level, bad", r"\[(?:[\w]+:)?(?:emerg|alert|crit|error)\]", RED),
            rule("level, warning", r"\[(?:[\w]+:)?warn\]", YELLOW),
            rule("level", r"\[(?:[\w]+:)?(?:notice|info|debug|trace\d)\]", BLUE),
            rule("code", r"\bAH\d{5}\b", CYAN),
            rule("tested", r"^Syntax OK$", GREEN),
            part(
                "error time",
                r"^\[([A-Z][a-z]{2} [A-Z][a-z]{2} \d{2} \d{2}:\d{2}:\d{2}(?:\.\d+)? \d{4})\]",
                GREY,
            ),
        ],
        general(),
        vec![path()],
    ])
}
fn git() -> Vec<Rule> {
    vec![
        rule(
            "conflict",
            r"^CONFLICT \([^)]+\):.*|^(?:<{7}|={7}|>{7})(?: .*)?$|\bboth modified:|^Automatic merge failed\b.*",
            RED,
        ),
        rule("refused", r"^(?:fatal|error):|! \[(?:remote )?rejected\]", RED),
        rule("warning", r"^(?:warning|hint):", YELLOW),
        rule("file header", r"^(?:diff --git|index [0-9a-f]+\.\.|\+\+\+ |--- ).*", BLUE),
        rule("place", r"^@@ .+? @@", CYAN),
        rule("added", r"^\+.*|^\s+(?:new file|renamed):.*", GREEN),
        rule("removed", r"^-.*|^\s+deleted:.*", RED),
        rule("changed", r"^\s+modified:.*", YELLOW),
        part("commit", r"^(?:commit |\* |\| )*([0-9a-f]{7,40})\b", YELLOW),
        rule("branch", r"\b(?:origin|upstream)/[\w./-]+|\bHEAD\b", CYAN),
    ]
}
fn ansible() -> Vec<Rule> {
    vec![
        part("failed", r"\b((?:failed|unreachable)=[1-9]\d*)\b", RED),
        part("changed", r"\b(changed=[1-9]\d*)\b", YELLOW),
        rule(
            "result, bad",
            r"^(?:fatal|failed|unreachable): \[[^\]]+\](?:: (?:FAILED|UNREACHABLE)!)?|^ERROR!.*",
            RED,
        ),
        rule("result, changed", r"^changed: \[[^\]]+\]", YELLOW),
        rule("result, ok", r"^ok: \[[^\]]+\]", GREEN),
        rule("result, skipped", r"^(?:skipping|included): \[[^\]]+\]|^\.\.\.ignoring", GREY),
        rule("warning", r"^\[(?:WARNING|DEPRECATION WARNING)\]:", YELLOW),
        rule("heading", r"^(?:PLAY RECAP|PLAY \[[^\]]*\]|TASK \[[^\]]*\]|RUNNING HANDLER \[[^\]]*\])", CYAN),
    ]
}
fn terraform() -> Vec<Rule> {
    vec![
        rule("error", r"(?:^|│ )Error:.*", RED),
        rule("warning", r"(?:^|│ )Warning:.*", YELLOW),
        rule("replaced", r"^\s*-/\+ .*|\bmust be replaced\b|# forces replacement", YELLOW),
        rule("destroyed", r"^\s*- .*|\bwill be destroyed\b|\b[1-9]\d* (?:to destroy|destroyed)\b", RED),
        rule("added", r"^\s*\+ .*|\bwill be created\b|\b[1-9]\d* (?:to add|added)\b", GREEN),
        rule("changed", r"^\s*~ .*|\bwill be updated in-place\b|\b[1-9]\d* (?:to change|changed)\b", YELLOW),
        rule(
            "complete",
            r"\b(?:Apply|Destroy|Creation|Modifications|Destruction) complete\b|^No changes\.|^Success!",
            GREEN,
        ),
        rule("unknown yet", r"\(known after apply\)|\(sensitive value\)", GREY),
        duration(),
    ]
}
fn json_logs() -> Vec<Rule> {
    let level = r#""(?:level|severity|lvl|log\.level|levelname)"\s*:\s*"#;
    let status = r#""(?:status|status_code|statusCode|code)"\s*:\s*"?"#;
    vec![
        part(
            "level, bad",
            &format!(r#"(?i){level}("(?:error|err|fatal|critical|crit|alert|emergency|panic)"|[56]0\b)"#),
            RED,
        ),
        part("level, warning", &format!(r#"(?i){level}("warn(?:ing)?"|40\b)"#), YELLOW),
        part("level", &format!(r#"(?i){level}("(?:info|notice|debug|trace)"|[123]0\b)"#), BLUE),
        part("5xx", &format!(r"{status}(5\d\d)\b"), RED),
        part("4xx", &format!(r"{status}(4\d\d)\b"), YELLOW),
        part("2xx and 3xx", &format!(r"{status}([23]\d\d)\b"), GREEN),
        part("error text", r#""(?:error|err|exception)"\s*:\s*("(?:[^"\\]|\\.)+")"#, RED),
        time(),
        uuid(),
        part("key", r#"("(?:[^"\\]|\\.)*")\s*:"#, GREY),
        ipv6(),
        ipv4(),
    ]
}

/// Every built-in profile, in the order they are offered.
pub static ALL: &[BuiltIn] = &[
    BuiltIn { id: "none", name: "None", description: "Nothing is coloured.", rules: none },
    BuiltIn {
        id: "standard",
        name: "Standard",
        description: "Errors, warnings, success words and addresses.",
        rules: general,
    },
    BuiltIn {
        id: "shell",
        name: "Shell",
        description: "Standard, with options and file paths.",
        rules: shell,
    },
    BuiltIn {
        id: "network",
        name: "Network gear",
        description: "Standard, with interfaces, link states and MAC addresses.",
        rules: network,
    },
    BuiltIn {
        id: "log",
        name: "Logs",
        description: "Standard, with times, HTTP codes, sizes and durations.",
        rules: log,
    },
    BuiltIn { id: "sql", name: "SQL", description: "SQL keywords.", rules: sql },
    BuiltIn {
        id: "linux",
        name: "Linux",
        description: "Sign-ins, the kernel, full disks, interfaces and paths.",
        rules: linux,
    },
    BuiltIn {
        id: "powershell",
        name: "Windows PowerShell",
        description: "Error records, commands, variables, services and paths.",
        rules: powershell,
    },
    BuiltIn {
        id: "cisco_ios",
        name: "Cisco IOS",
        description: "Log codes, interfaces, neighbours and counted errors.",
        rules: cisco_ios,
    },
    BuiltIn {
        id: "cisco_iosxe",
        name: "Cisco IOS XE",
        description: "Cisco IOS, with switch stacks and installs.",
        rules: cisco_iosxe,
    },
    BuiltIn {
        id: "routeros",
        name: "MikroTik RouterOS",
        description: "Log topics, links, interfaces and refused commands.",
        rules: routeros,
    },
    BuiltIn {
        id: "junos",
        name: "Juniper JunOS",
        description: "Interfaces, neighbours, commits and compared configurations.",
        rules: junos,
    },
    BuiltIn {
        id: "fortios",
        name: "FortiOS",
        description: "What the firewall let through or blocked, levels and interfaces.",
        rules: fortios,
    },
    BuiltIn {
        id: "eos",
        name: "Arista EOS",
        description: "Log codes, interfaces, neighbours and MLAG.",
        rules: eos,
    },
    BuiltIn {
        id: "aruba",
        name: "Aruba",
        description: "Event log levels, ports and refused commands.",
        rules: aruba,
    },
    BuiltIn {
        id: "opnsense",
        name: "OPNsense",
        description: "What the firewall passed or blocked, gateways and interfaces.",
        rules: opnsense,
    },
    BuiltIn {
        id: "proxmox",
        name: "Proxmox",
        description: "Tasks, guests, quorum, storage pools and Ceph.",
        rules: proxmox,
    },
    BuiltIn {
        id: "docker",
        name: "Docker",
        description: "Containers, health, build steps and images.",
        rules: docker,
    },
    BuiltIn {
        id: "kubernetes",
        name: "Kubernetes",
        description: "Pod states, events, resources and refused requests.",
        rules: kubernetes,
    },
    BuiltIn {
        id: "systemd",
        name: "Systemd",
        description: "Units, their states and why they stopped.",
        rules: systemd,
    },
    BuiltIn {
        id: "nginx",
        name: "Nginx",
        description: "Access codes, error levels and upstreams.",
        rules: nginx,
    },
    BuiltIn {
        id: "apache",
        name: "Apache",
        description: "Access codes, error levels and message codes.",
        rules: apache,
    },
    BuiltIn { id: "git", name: "Git", description: "Changes, conflicts, commits and branches.", rules: git },
    BuiltIn {
        id: "ansible",
        name: "Ansible",
        description: "Task results, changes and the recap.",
        rules: ansible,
    },
    BuiltIn {
        id: "terraform",
        name: "Terraform",
        description: "What a plan adds, changes and destroys.",
        rules: terraform,
    },
    BuiltIn {
        id: "json_logs",
        name: "JSON logs",
        description: "Levels, HTTP codes, errors, times and keys.",
        rules: json_logs,
    },
];
/// A built-in profile by its id.
#[must_use]
pub fn find(id: &str) -> Option<&'static BuiltIn> {
    ALL.iter().find(|b| b.id == id)
}

/// A built-in profile's rules; none for an id that isn't one.
#[must_use]
pub fn built_in(id: &str) -> Vec<Rule> {
    find(id).map(BuiltIn::rules).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{Colour, Highlighter};
    use super::*;

    /// A profile, a line, and the words it colours with their colours.
    type Case = (&'static str, &'static str, &'static [(&'static str, u8)]);

    /// What a line gets under a profile: each coloured piece of text and its palette colour.
    fn marks(id: &str, line: &str) -> Vec<(String, u8)> {
        let (h, bad) = Highlighter::new(&built_in(id));
        assert!(bad.is_empty(), "{id}: {bad:?}");
        let chars: Vec<char> = line.chars().collect();
        let mut out: Vec<_> = h
            .spans(line)
            .into_iter()
            .map(|(r, s)| {
                let text: String = chars[r.clone()].iter().collect();
                let c = match s.fg {
                    Some(Colour::Palette(c)) => c,
                    _ => 255,
                };
                (r.start, text, c)
            })
            .collect();
        out.sort();
        out.into_iter().map(|(_, t, c)| (t, c)).collect()
    }
    fn m(pairs: &[(&str, u8)]) -> Vec<(String, u8)> {
        pairs.iter().map(|(t, c)| ((*t).to_string(), *c)).collect()
    }

    #[test]
    fn ids_never_change() {
        let ids: Vec<_> = ALL.iter().map(|b| b.id).collect();
        for kept in ["none", "standard", "shell", "network", "log", "sql"] {
            assert!(ids.contains(&kept), "{kept}");
        }
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
        assert!(built_in("no-such").is_empty() && built_in("none").is_empty());
    }

    // What the six first profiles did before ADR 0054, line by line: a change here must be meant.
    #[test]
    fn the_first_profiles_still_mark_what_they_marked() {
        let cases: &[Case] = &[
            ("standard", "é ERROR at 10.0.0.1:22", &[("ERROR", 9), ("10.0.0.1:22", 13)]),
            ("standard", "terrors and errorless", &[]),
            ("standard", "Connection refused; Permission denied", &[("refused", 9), ("denied", 9)]),
            (
                "standard",
                "warning: deprecated, timed out",
                &[("warning", 11), ("deprecated", 11), ("timed out", 11)],
            ),
            (
                "standard",
                "OK done, tests passed, Successfully",
                &[("OK", 10), ("done", 10), ("passed", 10), ("Successfully", 10)],
            ),
            ("standard", "[INFO] debug notice", &[("INFO", 12), ("debug", 12), ("notice", 12)]),
            ("standard", "net 192.168.1.0/24 gw 192.168.1.1", &[("192.168.1.0/24", 13), ("192.168.1.1", 13)]),
            (
                "shell",
                "ls -la --color=auto /usr/local/bin",
                &[("-la", 14), ("--color", 14), ("/usr/local/bin", 12)],
            ),
            ("network", "Gi1/0/1 is administratively down", &[("Gi1/0/1", 14), ("administratively down", 9)]),
            (
                "network",
                "aabb.ccdd.eeff 00:11:22:33:44:55",
                &[("aabb.ccdd.eeff", 13), ("00:11:22:33:44:55", 13)],
            ),
            (
                "log",
                "2026-12-11 10:00:01.5 started at 10:00:02",
                &[("2026-12-11 10:00:01.5", 8), ("10:00:02", 8)],
            ),
            (
                "sql",
                "SELECT a FROM t WHERE b IS NULL",
                &[("SELECT", 12), ("FROM", 12), ("WHERE", 12), ("NULL", 12)],
            ),
            ("none", "error 10.0.0.1", &[]),
        ];
        for (id, line, want) in cases {
            assert_eq!(marks(id, line), m(want), "{id}: {line}");
        }
    }

    /// Every case here was wrong, or not found, before ADR 0054.
    #[test]
    fn common_formats_are_found_and_lookalikes_left_alone() {
        let cases: &[Case] = &[
            // Addresses: only ones that can be, and not part of a longer number.
            ("standard", "999.1.1.1 256.0.0.1 1.3.6.1.2.1.1 10.0.0.256", &[]),
            (
                "standard",
                "255.255.255.255 0.0.0.0/0 10.0.0.1:65535",
                &[("255.255.255.255", 13), ("0.0.0.0/0", 13), ("10.0.0.1:65535", 13)],
            ),
            (
                "standard",
                "::1 fe80::1%eth0 2001:db8::/32 (2001:db8:0:0:0:0:0:1) ::ffff:192.0.2.1",
                &[
                    ("::1", 13),
                    ("fe80::1%eth0", 13),
                    ("2001:db8::/32", 13),
                    ("2001:db8:0:0:0:0:0:1", 13),
                    ("::ffff:192.0.2.1", 13),
                ],
            ),
            (
                "standard",
                "net 2001:db8:: via 2001:db8:: fe80::, a :: b, abc::def_x",
                &[("2001:db8::", 13), ("2001:db8::", 13), ("fe80::", 13)],
            ),
            ("git", "--enable-feature", &[("--enable-feature", 9)]),
            ("git", "--- a/src/main.rs", &[("--- a/src/main.rs", 12)]),
            ("standard", "std::vec at 10:00:01 in std::chrono::seconds", &[]),
            // Words: good news isn't red, and phrases with "up" say nothing.
            ("standard", "0 errors, no warnings, 0 failed", &[]),
            ("standard", "10 errors, 3 failures", &[("errors", 9), ("failures", 9)]),
            ("standard", "set up, look up, up to date, not running; link up", &[("up", 10)]),
            ("standard", "CRIT severe host unreachable", &[("CRIT", 9), ("severe", 9), ("unreachable", 9)]),
            // MAC addresses in each vendor's way, and interfaces.
            (
                "network",
                "aabb-ccdd-eeff 00-11-22-33-44-55 aabbcc-ddeeff",
                &[("aabb-ccdd-eeff", 13), ("00-11-22-33-44-55", 13), ("aabbcc-ddeeff", 13)],
            ),
            (
                "network",
                "Ethernet0/1 Port-channel10 ge-0/0/1.0 enp3s0f1 eth0.100 Gi1/0/1. Po lowest",
                &[
                    ("Ethernet0/1", 14),
                    ("Port-channel10", 14),
                    ("ge-0/0/1.0", 14),
                    ("enp3s0f1", 14),
                    ("eth0.100", 14),
                    ("Gi1/0/1", 14),
                ],
            ),
            ("network", "no shutdown", &[]),
            ("network", "notconnect err-disabled", &[("notconnect", 9), ("err-disabled", 9)]),
            // Times with their offsets, codes only where they are ones, and measures.
            (
                "log",
                "2026-12-11T10:00:01+01:00 2026-12-11T10:00:01.123Z 2026-12-11 10:00:01,123 -0500",
                &[
                    ("2026-12-11T10:00:01+01:00", 8),
                    ("2026-12-11T10:00:01.123Z", 8),
                    ("2026-12-11 10:00:01,123 -0500", 8),
                ],
            ),
            (
                "log",
                "status=503 code: 404 HTTP/1.1 200 and 500 rows",
                &[("503", 9), ("404", 11), ("200", 10)],
            ),
            (
                "log",
                "12ms 1.5s 2m30s 1h5m 512 KiB 1.2GB 3 bytes",
                &[
                    ("12ms", 6),
                    ("1.5s", 6),
                    ("2m30s", 6),
                    ("1h5m", 6),
                    ("512 KiB", 6),
                    ("1.2GB", 6),
                    ("3 bytes", 6),
                ],
            ),
            (
                "log",
                "id 3f2a1b4c-5d6e-4f70-8a9b-0c1d2e3f4a5b",
                &[("3f2a1b4c-5d6e-4f70-8a9b-0c1d2e3f4a5b", 6)],
            ),
            ("linux", "97% 40% 0.95% 100%", &[("97%", 11), ("100%", 11)]),
            (
                "shell",
                "~/bin ./a/b '/etc/ssh/sshd_config' https://example.org/a/b and/or 1/2",
                &[("~/bin", 12), ("./a/b", 12), ("/etc/ssh/sshd_config", 12)],
            ),
        ];
        for (id, line, want) in cases {
            assert_eq!(marks(id, line), m(want), "{id}: {line}");
        }
    }

    /// Made-up output for each profile added by ADR 0054, against a copy with what is coloured in it: `‹9:text›`.
    /// After a change that is meant, run with `SHELLGLOW_UPDATE_FIXTURES=1` and read the difference.
    #[test]
    fn each_profile_marks_its_fixture_as_reviewed() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/highlight");
        let update = std::env::var_os("SHELLGLOW_UPDATE_FIXTURES").is_some();
        for b in ALL.iter().skip(6) {
            let text = std::fs::read_to_string(dir.join(format!("{}.txt", b.id))).unwrap().replace('\r', "");
            let (h, bad) = Highlighter::new(&b.rules());
            assert!(bad.is_empty(), "{}: {bad:?}", b.id);
            let (mut out, mut coloured) = (String::new(), 0);
            for line in text.lines() {
                let chars: Vec<char> = line.chars().collect();
                let mut spans = h.spans(line);
                spans.sort_by_key(|(r, _)| r.start);
                let mut at = 0;
                for (r, s) in spans {
                    out.extend(&chars[at..r.start]);
                    out.push_str(&format!("‹{}:", s.fg.unwrap()));
                    out.extend(&chars[r.clone()]);
                    out.push('›');
                    coloured += r.len();
                    at = r.end;
                }
                out.extend(&chars[at..]);
                out.push('\n');
            }
            let kept = dir.join(format!("{}.marked.txt", b.id));
            if update {
                std::fs::write(&kept, &out).unwrap();
            }
            // Restrained: most of what is on the screen stays as it was (what a diff or plan changes is the point).
            if !["git", "terraform", "json_logs"].contains(&b.id) {
                assert!(coloured * 10 < text.chars().count() * 6, "{}: {coloured} characters coloured", b.id);
            }
            assert_eq!(out, std::fs::read_to_string(&kept).unwrap().replace('\r', ""), "{}", b.id);
        }
    }
}
