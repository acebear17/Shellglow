// SPDX-License-Identifier: GPL-3.0-only
//! Every OpenSSH client directive Shellglow knows: how its values combine, what it expands, whether it runs
//! a local program, and how far Shellglow's own SSH engine applies it. The table is the source of the
//! compatibility matrix in `docs/openssh-compatibility.md`; being parsed never counts as being supported.

/// How lines of one directive combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Multiplicity {
    /// The first value obtained wins (most directives).
    First,
    /// Every line adds to the list (`IdentityFile`, `CertificateFile`, the forwards, `SendEnv`).
    Accumulate,
}

/// How far Shellglow applies a directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Support {
    /// Shellglow's own SSH engine applies it.
    Native,
    /// The native engine applies part of it; the note says which part.
    Partial,
    /// Read, resolved and kept with the host, and written back on export; the native engine does not
    /// apply it.
    Preserved,
    /// Only the system OpenSSH client can apply it (`docs/adr/0046`).
    System,
    /// Shellglow's own settings decide this for every host (policy may lock them); the value is kept and
    /// compared with them.
    Governed,
    /// Obsolete: OpenSSH ignores it too.
    Deprecated,
    /// Not a directive Shellglow knows. OpenSSH refuses it unless `IgnoreUnknown` names it.
    Unknown,
}

impl Support {
    /// A word for the matrix and the inspector.
    pub fn word(self) -> &'static str {
        match self {
            Support::Native => "native",
            Support::Partial => "partial",
            Support::Preserved => "preserved",
            Support::System => "system client only",
            Support::Governed => "Shellglow setting",
            Support::Deprecated => "deprecated",
            Support::Unknown => "unknown",
        }
    }
}

/// Which `%` tokens a directive expands (ssh_config(5), TOKENS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tokens {
    None,
    /// `%%` and `%h` (`HostName`).
    Host,
    /// `%%`, `%h`, `%n`, `%p` and `%r` (`ProxyCommand`, `ProxyJump`).
    Proxy,
    /// Every connection token.
    Full,
    /// Every connection token and `%T` (`LocalCommand`).
    LocalCommand,
    /// Every connection token and `%f`, `%H`, `%I`, `%K`, `%t` (`KnownHostsCommand`).
    KnownHostsCommand,
}

/// One directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Directive {
    /// The name as the manual writes it.
    pub name: &'static str,
    pub multiplicity: Multiplicity,
    pub support: Support,
    /// Runs or loads a local program. Such a directive is kept as inactive data until its use is
    /// authorised and policy permits it (`ssh_config.local_commands`).
    pub executable: bool,
    pub tokens: Tokens,
    /// Expands `${NAME}` from the environment.
    pub env: bool,
    /// Expands a leading `~`.
    pub tilde: bool,
    /// The Shellglow setting (and policy key) that governs it, if any.
    pub policy: Option<&'static str>,
    /// What Shellglow does with it, for people.
    pub note: &'static str,
}

const fn d(name: &'static str, support: Support, note: &'static str) -> Directive {
    Directive {
        name,
        multiplicity: Multiplicity::First,
        support,
        executable: false,
        tokens: Tokens::None,
        env: false,
        tilde: false,
        policy: None,
        note,
    }
}

impl Directive {
    const fn many(self) -> Self {
        Self { multiplicity: Multiplicity::Accumulate, ..self }
    }
    const fn runs(self) -> Self {
        Self { executable: true, ..self }
    }
    const fn tokens(self, tokens: Tokens) -> Self {
        Self { tokens, ..self }
    }
    const fn path(self) -> Self {
        Self { env: true, tilde: true, ..self }
    }
    const fn tilde(self) -> Self {
        Self { tilde: true, ..self }
    }
    const fn policy(self, key: &'static str) -> Self {
        Self { policy: Some(key), ..self }
    }
}

use Support::{Deprecated, Governed, Native, Partial, Preserved, System};

/// Every client directive of ssh_config(5) (OpenSSH 10), in the manual's order.
pub const CATALOGUE: &[Directive] = &[
    d("Host", Native, "Resolved by Shellglow: patterns, negation and several patterns per line."),
    d("Match", Partial, "host, originalhost, user, localuser, tagged, all, final, canonical, sessiontype and command are evaluated; exec and localnetwork are never run and their blocks stay inactive."),
    d("AddKeysToAgent", Preserved, "Shellglow never adds keys to an agent."),
    d("AddressFamily", Preserved, "The native engine uses whichever address answers."),
    d("BatchMode", Preserved, "Shellglow asks in the window, never on a terminal."),
    d("BindAddress", System, "Only the system client binds a local address."),
    d("BindInterface", System, "Only the system client binds a local interface."),
    d("CanonicalDomains", System, "Canonicalisation needs DNS lookups Shellglow does not make while reading a configuration."),
    d("CanonicalizeFallbackLocal", System, "See CanonicalizeHostname."),
    d("CanonicalizeHostname", System, "Names are not canonicalised; a final pass is still made, with the name as written."),
    d("CanonicalizeMaxDots", System, "See CanonicalizeHostname."),
    d("CanonicalizePermittedCNAMEs", System, "See CanonicalizeHostname."),
    d("CASignatureAlgorithms", Governed, "Shellglow's algorithm settings apply.").policy("ssh.host_key_algorithms"),
    d("CertificateFile", Partial, "The first user certificate is read at connection time and offered only with a matching key. Other certificates are kept.").many().tokens(Tokens::Full).path(),
    d("ChannelTimeout", Preserved, "Not applied by the native engine."),
    d("CheckHostIP", Preserved, "The native engine checks the host key against the name only."),
    d("Ciphers", Governed, "Shellglow's cipher list (and policy) applies; the host's list is compared with it.").policy("ssh.ciphers"),
    d("ClearAllForwardings", Preserved, "Shellglow's forwards are started one by one."),
    d("Compression", Native, "Applied, unless policy decides it.").policy("ssh.compression"),
    d("ConnectionAttempts", Preserved, "Shellglow tries once, then reconnects by its own setting."),
    d("ConnectTimeout", Preserved, "Shellglow waits by its own limit."),
    d("ControlMaster", System, "The native engine shares one connection per host by itself."),
    d("ControlPath", System, "See ControlMaster.").tokens(Tokens::Full).path(),
    d("ControlPersist", System, "See ControlMaster."),
    d("DynamicForward", Native, "Applied as a SOCKS forward on TCP ports; Unix sockets are kept, not used.").many().policy("forwarding.enabled"),
    d("EnableEscapeCommandline", System, "Shellglow has no escape command line."),
    d("EnableSSHKeysign", System, "Host-based sign-in is left to the system client.").runs(),
    d("EscapeChar", System, "Shellglow has no escape character."),
    d("ExitOnForwardFailure", Preserved, "A forward that fails is reported, the connection stays."),
    d("FingerprintHash", Preserved, "Shellglow shows SHA-256 fingerprints."),
    d("ForkAfterAuthentication", System, "Only the system client goes to the background."),
    d("ForwardAgent", Native, "yes and no are applied, unless policy decides it; a socket path turns it on with the system agent, not that socket.").policy("ssh.agent_forwarding").path(),
    d("ForwardX11", Native, "Applied, unless policy decides it.").policy("ssh.x11_forwarding"),
    d("ForwardX11Timeout", Preserved, "Not applied by the native engine."),
    d("ForwardX11Trusted", Native, "Applied. Policy can require untrusted forwarding, never trusted.").policy("ssh.x11_untrusted"),
    d("GatewayPorts", Governed, "Shellglow's forwarding settings decide who may connect.").policy("forwarding.allow_non_loopback_bind"),
    d("GlobalKnownHostsFile", Partial, "Resolved, so the files can be imported; the native engine keeps its own list of server keys.").tilde(),
    d("GSSAPIAuthentication", System, "Kerberos sign-in is left to the system client."),
    d("GSSAPIDelegateCredentials", System, "See GSSAPIAuthentication."),
    d("HashKnownHosts", Preserved, "Shellglow keeps its own list of server keys."),
    d("HostbasedAcceptedAlgorithms", System, "Host-based sign-in is left to the system client."),
    d("HostbasedAuthentication", System, "Host-based sign-in is left to the system client."),
    d("HostKeyAlgorithms", Governed, "Shellglow's host key list (and policy) applies.").policy("ssh.host_key_algorithms"),
    d("HostKeyAlias", Partial, "Resolved and used to find the server's key when known hosts are imported; the native engine looks keys up by address.").tokens(Tokens::Full),
    d("Hostname", Native, "Applied.").tokens(Tokens::Host),
    d("IdentitiesOnly", Partial, "yes with an IdentityFile stops agent keys being tried for the host."),
    d("IdentityAgent", Partial, "none turns the agent off and SSH_AUTH_SOCK means the system agent; another socket is kept, not used.").policy("ssh.agent").tokens(Tokens::Full).path(),
    d("IdentityFile", Partial, "Tries local keys in order, skipping missing files. Additional paths must be literal or start with ~/.").many().tokens(Tokens::Full).path(),
    d("IgnoreUnknown", Native, "Unknown directives it names are not reported as errors."),
    d("Include", Native, "Followed inside approved folders, with limits (docs/adr/0045)."),
    d("IPQoS", Preserved, "Not applied by the native engine."),
    d("KbdInteractiveAuthentication", Preserved, "Shellglow offers every sign-in method the server accepts."),
    d("KbdInteractiveDevices", Preserved, "Not applied by the native engine."),
    d("KexAlgorithms", Governed, "Shellglow's key exchange list (and policy) applies.").policy("ssh.kex"),
    d("KnownHostsCommand", Preserved, "Never run; kept as inactive text.").runs().tokens(Tokens::KnownHostsCommand).path(),
    d("LocalCommand", Preserved, "Never run by the native engine; kept as inactive text.").runs().tokens(Tokens::LocalCommand),
    d("LocalForward", Native, "Applied on TCP ports; Unix sockets are kept, not used.").many().policy("forwarding.enabled").path(),
    d("LogLevel", Preserved, "Shellglow keeps its own logs."),
    d("LogVerbose", Preserved, "Shellglow keeps its own logs."),
    d("MACs", Governed, "Shellglow's MAC list (and policy) applies.").policy("ssh.macs"),
    d("NoHostAuthenticationForLocalhost", Preserved, "Shellglow checks every server key."),
    d("NumberOfPasswordPrompts", Preserved, "Shellglow asks in the window."),
    d("ObscureKeystrokeTiming", Preserved, "Not applied by the native engine."),
    d("PasswordAuthentication", Preserved, "Shellglow offers every sign-in method the server accepts."),
    d("PermitLocalCommand", Preserved, "Shellglow never runs LocalCommand itself."),
    d("PermitRemoteOpen", Preserved, "Not applied by the native engine."),
    d("PKCS11Provider", System, "Loads a library: never loaded by Shellglow, and kept inactive.").runs(),
    d("Port", Native, "Applied."),
    d("PreferredAuthentications", Preserved, "Shellglow tries the host's key, then the agent, then a password."),
    d("ProxyCommand", Native, "Runs a local program: named before its host is imported, and never run when policy forbids it.").runs().tokens(Tokens::Proxy),
    d("ProxyJump", Native, "Applied, hop by hop.").tokens(Tokens::Proxy),
    d("ProxyUseFdpass", System, "Only the system client takes a passed descriptor."),
    d("PubkeyAcceptedAlgorithms", Governed, "For a person's own keys Shellglow picks the algorithm; older ones only where its setting (or policy) allows them.").policy("ssh.allow_legacy_algorithms"),
    d("PubkeyAuthentication", Preserved, "Shellglow offers every sign-in method the server accepts."),
    d("RefuseConnection", Preserved, "A host that refuses connections is reported."),
    d("RekeyLimit", Preserved, "The native engine rekeys by its own limits."),
    d("RemoteCommand", Native, "Applied.").tokens(Tokens::Full),
    d("RemoteForward", Native, "Applied on TCP ports; Unix sockets are kept, not used.").many().policy("forwarding.enabled").path(),
    d("RequestTTY", Preserved, "Shellglow asks for a terminal for every shell."),
    d("RequiredRSASize", Preserved, "Shellglow's algorithm settings apply."),
    d("RevokedHostKeys", Preserved, "Not applied by the native engine.").tokens(Tokens::Full).path(),
    d("SecurityKeyProvider", System, "Loads a library: never loaded by Shellglow, and kept inactive.").runs().tilde(),
    d("SendEnv", Preserved, "Shellglow sends the variables SetEnv names.").many(),
    d("ServerAliveCountMax", Preserved, "The native engine gives up after three missed answers."),
    d("ServerAliveInterval", Native, "Applied, unless policy fixes it.").policy("ssh.keepalive_secs"),
    d("SessionType", Preserved, "Shellglow opens the kind of session asked for."),
    d("SetEnv", Native, "Applied; TERM sets the terminal type."),
    d("StdinNull", System, "Only the system client reads no input."),
    d("StreamLocalBindMask", Preserved, "Unix socket forwards are not used."),
    d("StreamLocalBindUnlink", Preserved, "Unix socket forwards are not used."),
    d("StrictHostKeyChecking", Governed, "Shellglow's setting for unknown host keys (and policy) applies.").policy("ssh.strict_host_keys"),
    d("SyslogFacility", Preserved, "Shellglow keeps its own logs."),
    d("Tag", Native, "Resolved, for Match tagged."),
    d("TCPKeepAlive", Preserved, "Not applied by the native engine."),
    d("Tunnel", System, "Only the system client opens tun devices."),
    d("TunnelDevice", System, "See Tunnel."),
    d("UpdateHostKeys", Preserved, "Shellglow keeps its own list of server keys."),
    d("User", Native, "Applied."),
    d("UserKnownHostsFile", Partial, "Resolved, so the files can be imported; the native engine keeps its own list of server keys.").tokens(Tokens::Full).path(),
    d("VerifyHostKeyDNS", Preserved, "Shellglow does not look host keys up in DNS."),
    d("VersionAddendum", Preserved, "Not applied by the native engine."),
    d("VisualHostKey", Preserved, "Shellglow shows fingerprints in the window."),
    d("WarnWeakCrypto", Preserved, "Shellglow's algorithm settings decide what is offered."),
    d("XAuthLocation", Preserved, "Not used: Shellglow finds xauth itself for untrusted X11 forwarding; kept as inactive text.").runs().tilde(),
    // Obsolete names OpenSSH still accepts and ignores.
    d("Cipher", Deprecated, "SSH protocol 1 only."),
    d("CompressionLevel", Deprecated, "Removed from OpenSSH."),
    d("Protocol", Deprecated, "Only protocol 2 exists."),
    d("RhostsRSAAuthentication", Deprecated, "SSH protocol 1 only."),
    d("RSAAuthentication", Deprecated, "SSH protocol 1 only."),
    d("UsePrivilegedPort", Deprecated, "Removed from OpenSSH."),
    d("UseRoaming", Deprecated, "Removed from OpenSSH."),
];

/// Older names OpenSSH still reads as another directive.
const ALIASES: &[(&str, &str)] = &[
    ("challengeresponseauthentication", "kbdinteractiveauthentication"),
    ("skeyauthentication", "kbdinteractiveauthentication"),
    ("tisauthentication", "kbdinteractiveauthentication"),
    ("pubkeyacceptedkeytypes", "pubkeyacceptedalgorithms"),
    ("hostbasedkeytypes", "hostbasedacceptedalgorithms"),
    ("hostbasedacceptedkeytypes", "hostbasedacceptedalgorithms"),
    ("dsaauthentication", "pubkeyauthentication"),
];

/// The directive a keyword names, in any case and by any of its names.
pub fn lookup(keyword: &str) -> Option<&'static Directive> {
    let key = keyword.to_lowercase();
    let key = ALIASES.iter().find(|(old, _)| *old == key).map_or(key.as_str(), |(_, new)| new);
    CATALOGUE.iter().find(|d| d.name.eq_ignore_ascii_case(key))
}

/// Directives that are only `yes` or `no`, written in lower case (OpenSSH also reads `true` and `false`).
const FLAGS: &[&str] = &[
    "BatchMode",
    "CanonicalizeFallbackLocal",
    "CheckHostIP",
    "ClearAllForwardings",
    "Compression",
    "EnableEscapeCommandline",
    "EnableSSHKeysign",
    "ExitOnForwardFailure",
    "ForkAfterAuthentication",
    "ForwardX11",
    "ForwardX11Trusted",
    "GatewayPorts",
    "HashKnownHosts",
    "HostbasedAuthentication",
    "IdentitiesOnly",
    "KbdInteractiveAuthentication",
    "NoHostAuthenticationForLocalhost",
    "PasswordAuthentication",
    "PermitLocalCommand",
    "ProxyUseFdpass",
    "StdinNull",
    "StreamLocalBindUnlink",
    "TCPKeepAlive",
    "VisualHostKey",
];

/// The most values a directive takes; `None` for those that take a list or the rest of the line.
fn most_values(name: &str) -> Option<usize> {
    match name {
        "ProxyCommand"
        | "LocalCommand"
        | "RemoteCommand"
        | "KnownHostsCommand"
        | "ProxyJump"
        | "SendEnv"
        | "SetEnv"
        | "UserKnownHostsFile"
        | "GlobalKnownHostsFile"
        | "CanonicalDomains"
        | "CanonicalizePermittedCNAMEs"
        | "PermitRemoteOpen"
        | "ChannelTimeout"
        | "LogVerbose"
        | "VersionAddendum"
        | "RefuseConnection" => None,
        "LocalForward" | "RemoteForward" | "AddKeysToAgent" | "IPQoS" | "RekeyLimit" => Some(2),
        _ => Some(1),
    }
}

/// Why OpenSSH would refuse a directive's values, as far as that is the same in every version: how many
/// there are, and yes/no, number and time values. Names that grow with OpenSSH (algorithms, log levels) are
/// not judged, since a newer client may know them.
pub fn refused(d: &Directive, args: &[String]) -> Option<String> {
    if d.support == Support::Deprecated {
        return None;
    }
    let first = args.first().map(String::as_str).unwrap_or_default();
    let shown = super::clean(first);
    let wrong = |what: &str| Some(format!("{} {shown} is not {what}", d.name));
    match d.name {
        "Port" if !first.parse::<u16>().is_ok_and(|p| p > 0) => return wrong("a port number"),
        "ConnectionAttempts" | "NumberOfPasswordPrompts" | "ServerAliveCountMax"
            if !first.parse::<i32>().is_ok_and(|n| n >= 0) =>
        {
            return wrong("a number");
        }
        "ConnectTimeout" | "ServerAliveInterval" if first != "none" && seconds(first).is_none() => {
            return wrong("a time");
        }
        "AddressFamily" if !["any", "inet", "inet6"].contains(&first) => {
            return wrong("any, inet or inet6");
        }
        name if FLAGS.contains(&name) && !["yes", "no", "true", "false"].contains(&first) => {
            return wrong("yes or no");
        }
        _ => {}
    }
    let most = most_values(d.name)?;
    (args.len() > most).then(|| format!("too many values for {}: OpenSSH reads at most {most}", d.name))
}

/// A time as OpenSSH writes it: numbers, each with an optional unit (`90`, `1m30s`).
pub(crate) fn seconds(text: &str) -> Option<u32> {
    let mut total = 0u32;
    let mut number = None;
    for ch in text.chars() {
        if let Some(n) = ch.to_digit(10) {
            number = Some(number.unwrap_or(0u32).checked_mul(10)?.checked_add(n)?);
            continue;
        }
        let unit = match ch.to_ascii_lowercase() {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86400,
            'w' => 604800,
            _ => return None,
        };
        total = total.checked_add(number.take()?.checked_mul(unit)?)?;
    }
    if text.is_empty() { None } else { total.checked_add(number.unwrap_or_default()) }
}

/// The key a value is filed under: the lower-case name of the directive it means, or the keyword itself for
/// one Shellglow does not know.
pub fn key_of(keyword: &str) -> String {
    lookup(keyword).map_or_else(|| keyword.to_lowercase(), |d| d.name.to_lowercase())
}
