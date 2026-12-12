// SPDX-License-Identifier: GPL-3.0-only
//! What enterprise policy does to a resolved configuration. Policy only tightens: a configuration file can
//! never turn on something an organisation turned off (ADR 0004 M3, AGENTS.md).

use super::pattern;
use super::resolve::{Effective, Setting};
use shellglow_policy::Resolved;

/// Whether directives that run a local program may ever be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandRule {
    /// Never: they stay inactive data.
    Off,
    /// After a person confirms each one.
    #[default]
    Ask,
}

/// The policy decisions that bear on an OpenSSH configuration. A field that is `None` is not decided by
/// policy, so the configuration's value stands (within Shellglow's own settings).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restrictions {
    pub agent_forwarding: Option<bool>,
    pub x11_forwarding: Option<bool>,
    /// `ssh.x11_untrusted` is locked to on. Locked to off, it never makes a host trusted (ADR 0041).
    pub x11_untrusted: bool,
    pub compression: Option<bool>,
    /// `forwarding.enabled`, when locked.
    pub forwarding: Option<bool>,
    /// `forwarding.allow_non_loopback_bind`, when locked.
    pub non_loopback_bind: Option<bool>,
    /// `ssh.agent` is locked to off.
    pub agent_off: bool,
    pub keepalive_secs: Option<u32>,
    /// `ssh.strict_host_keys`, when locked: `ask`, `accept_new` or `strict`.
    pub strict_host_keys: Option<String>,
    pub kex: Option<Vec<String>>,
    pub ciphers: Option<Vec<String>>,
    pub macs: Option<Vec<String>>,
    pub host_key_algorithms: Option<Vec<String>>,
    /// `ssh.allow_legacy_algorithms` is locked to off.
    pub legacy_off: bool,
    /// `ssh_config.local_commands`.
    pub local_commands: CommandRule,
    /// Whether `ssh_config.local_commands` is locked.
    pub local_commands_locked: bool,
    /// `ssh.system_client`.
    pub system_client: bool,
}

/// What policy does to one setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Not used at all.
    Blocked,
    /// Policy's value is used instead.
    Replaced(String),
    /// Some of the values are left out.
    Narrowed(Vec<String>),
}

/// A setting policy changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restriction {
    /// The policy key that decides it.
    pub policy: &'static str,
    pub effect: Effect,
    pub message: String,
}

impl Restrictions {
    /// Read from Shellglow's settings: only locked values restrict.
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        Self::read(|key| settings.get(key))
    }

    /// Read through any lookup, such as a [`shellglow_policy::Policy`] alone.
    pub fn read(get: impl Fn(&str) -> Resolved) -> Self {
        let locked = |key: &str| Some(get(key)).filter(|r| r.locked);
        let flag = |key: &str| locked(key).map(|r| r.as_bool());
        // As the native engine: the older algorithms are offered only where they are allowed, and forbidding
        // them bounds every list even when the lists themselves are left alone.
        let legacy = get("ssh.allow_legacy_algorithms");
        let (older, bounded) = (legacy.as_bool(), legacy.locked && !legacy.as_bool());
        let list = |key: &str| {
            Some(get(key)).filter(|r| r.locked || bounded).map(|r| {
                r.as_list().iter().filter(|n| older || !is_legacy(n)).cloned().collect::<Vec<String>>()
            })
        };
        let commands = get("ssh_config.local_commands");
        Self {
            agent_forwarding: flag("ssh.agent_forwarding"),
            x11_forwarding: flag("ssh.x11_forwarding"),
            x11_untrusted: flag("ssh.x11_untrusted") == Some(true),
            compression: flag("ssh.compression"),
            forwarding: flag("forwarding.enabled"),
            non_loopback_bind: flag("forwarding.allow_non_loopback_bind"),
            agent_off: locked("ssh.agent").is_some_and(|r| r.as_str() == "off"),
            keepalive_secs: locked("ssh.keepalive_secs").and_then(|r| u32::try_from(r.as_int()).ok()),
            strict_host_keys: locked("ssh.strict_host_keys").map(|r| r.as_str().to_string()),
            kex: list("ssh.kex"),
            ciphers: list("ssh.ciphers"),
            macs: list("ssh.macs"),
            host_key_algorithms: list("ssh.host_key_algorithms"),
            legacy_off: bounded,
            local_commands: if commands.as_str() == "off" { CommandRule::Off } else { CommandRule::Ask },
            local_commands_locked: commands.locked,
            system_client: get("ssh.system_client").as_bool(),
        }
    }
}

/// SHA-1 and CBC: what `ssh.allow_legacy_algorithms` is about.
pub(super) fn is_legacy(name: &str) -> bool {
    name.ends_with("-sha1") || name.ends_with("-cbc") || LEGACY_KEYS.contains(&name)
}

/// Signatures made with SHA-1.
const LEGACY_KEYS: [&str; 2] = ["ssh-rsa", "ssh-rsa-cert-v01@openssh.com"];

/// Whether a name or pattern lets a SHA-1 signature in.
pub(super) fn names_legacy_key(pattern: &str) -> bool {
    LEGACY_KEYS.iter().any(|k| pattern::wildcard(pattern, k))
}

/// A person's own keys: policy says which server keys are accepted, and nothing about these except that
/// older signatures are not made.
fn own_keys(s: &Setting, legacy_off: bool) -> Option<Restriction> {
    let list = s.first();
    if !legacy_off || list.starts_with('-') {
        return None;
    }
    let names = list.trim_start_matches(['+', '^']).split(',');
    let refused: Vec<String> = names.filter(|n| names_legacy_key(n)).map(str::to_string).collect();
    if refused.is_empty() {
        return None;
    }
    let message = format!("your organisation does not allow older algorithms ({})", refused.join(", "));
    restriction("ssh.allow_legacy_algorithms", Effect::Narrowed(refused), message)
}

fn yes(word: &str) -> bool {
    !matches!(word.to_lowercase().as_str(), "no" | "false" | "none" | "")
}

fn restriction(policy: &'static str, effect: Effect, message: String) -> Option<Restriction> {
    Some(Restriction { policy, effect, message })
}

/// A yes/no setting against a locked policy value.
fn locked_flag(s: &Setting, policy: &'static str, locked: Option<bool>) -> Option<Restriction> {
    let want = yes(s.first());
    match locked? {
        false if want => {
            restriction(policy, Effect::Blocked, format!("{} is turned off by your organisation", s.name))
        }
        true if !want => restriction(
            policy,
            Effect::Replaced("yes".into()),
            format!("{} is turned on by your organisation", s.name),
        ),
        _ => None,
    }
}

/// An algorithm list against a locked policy list. `-` lists only take away, so they never go beyond it.
fn algorithms(s: &Setting, policy: &'static str, allowed: Option<&Vec<String>>) -> Option<Restriction> {
    let allowed = allowed?;
    let list = s.first();
    if list.starts_with('-') {
        return None;
    }
    let names = list.trim_start_matches(['+', '^']).split(',');
    let refused: Vec<String> = names
        .filter(|n| !n.is_empty() && !allowed.iter().any(|a| pattern::wildcard(n, a)))
        .map(str::to_string)
        .collect();
    if refused.is_empty() {
        return None;
    }
    let message = format!("your organisation does not allow {} for {}", refused.join(", "), s.name);
    restriction(policy, Effect::Narrowed(refused), message)
}

impl Effective {
    /// Mark what policy restricts and what needs a person's confirmation.
    pub fn apply_policy(&mut self, r: &Restrictions) {
        let permit = self.value("permitlocalcommand").is_some_and(yes);
        // As it will be once policy has its say.
        let x11 = r.x11_forwarding.unwrap_or_else(|| self.value("forwardx11").is_some_and(yes));
        for s in &mut self.settings {
            if s.values.is_empty() || s.is_default() {
                continue;
            }
            let executable = s.is_executable() && meaningful(s, permit, x11);
            s.needs_confirmation = executable && r.local_commands == CommandRule::Ask;
            s.restriction = match s.key.as_str() {
                _ if executable && r.local_commands == CommandRule::Off => restriction(
                    "ssh_config.local_commands",
                    Effect::Blocked,
                    format!("{} runs a program on this computer, which your settings do not allow", s.name),
                ),
                "forwardagent" => locked_flag(s, "ssh.agent_forwarding", r.agent_forwarding),
                "forwardx11" => locked_flag(s, "ssh.x11_forwarding", r.x11_forwarding),
                "forwardx11trusted" if r.x11_untrusted && yes(s.first()) => restriction(
                    "ssh.x11_untrusted",
                    Effect::Replaced("no".into()),
                    "your organisation requires untrusted X11 forwarding".into(),
                ),
                "compression" => locked_flag(s, "ssh.compression", r.compression),
                "identityagent" if r.agent_off && !s.first().eq_ignore_ascii_case("none") => restriction(
                    "ssh.agent",
                    Effect::Blocked,
                    "your organisation has turned SSH agents off".into(),
                ),
                "localforward" | "remoteforward" | "dynamicforward" => forwards(s, r),
                "gatewayports" if r.non_loopback_bind == Some(false) && yes(s.first()) => restriction(
                    "forwarding.allow_non_loopback_bind",
                    Effect::Blocked,
                    "your organisation only allows forwards on this computer's own addresses".into(),
                ),
                "serveraliveinterval" => {
                    r.keepalive_secs.filter(|k| k.to_string() != s.first()).and_then(|k| {
                        restriction(
                            "ssh.keepalive_secs",
                            Effect::Replaced(k.to_string()),
                            format!("your organisation sets the keep-alive interval to {k} seconds"),
                        )
                    })
                }
                "stricthostkeychecking" => r.strict_host_keys.as_ref().and_then(|mode| {
                    let theirs = match mode.as_str() {
                        "strict" => "yes",
                        "accept_new" => "accept-new",
                        _ => "ask",
                    };
                    (!s.first().eq_ignore_ascii_case(theirs)).then(|| Restriction {
                        policy: "ssh.strict_host_keys",
                        effect: Effect::Replaced(theirs.into()),
                        message: format!("your organisation decides unknown host keys: {theirs}"),
                    })
                }),
                "ciphers" => algorithms(s, "ssh.ciphers", r.ciphers.as_ref()),
                "kexalgorithms" => algorithms(s, "ssh.kex", r.kex.as_ref()),
                "macs" => algorithms(s, "ssh.macs", r.macs.as_ref()),
                "hostkeyalgorithms" | "casignaturealgorithms" => {
                    algorithms(s, "ssh.host_key_algorithms", r.host_key_algorithms.as_ref())
                }
                "pubkeyacceptedalgorithms" => own_keys(s, r.legacy_off),
                _ => None,
            };
        }
    }

    /// Settings that run a local program and would be used, so a person must confirm them first.
    pub fn needing_confirmation(&self) -> Vec<&Setting> {
        self.settings.iter().filter(|s| s.needs_confirmation).collect()
    }
}

/// Whether an executable directive would do anything: not `none`, and `LocalCommand` only with
/// `PermitLocalCommand yes`, `XAuthLocation` only with X11 forwarding on, and `EnableSSHKeysign` only as `yes`.
fn meaningful(s: &Setting, permit_local_command: bool, x11: bool) -> bool {
    !s.first().eq_ignore_ascii_case("none")
        && (s.key != "localcommand" || permit_local_command)
        && (s.key != "xauthlocation" || x11)
        && (s.key != "enablesshkeysign" || yes(s.first()))
}

/// Whether a forward listens beyond this computer. The address is what comes before the port: `addr:port`,
/// `addr/port` or `[v6]:port`. None at all means this computer only; an empty one, as in `:8080`, means
/// every address, like `*`.
fn binds_widely(bind: &str) -> bool {
    // A Unix socket.
    if bind.starts_with('/') {
        return false;
    }
    let Some((address, _)) = bind.rsplit_once([':', '/']) else { return false };
    !["localhost", "127.0.0.1", "::1"].contains(&address.trim_matches(['[', ']']))
}

fn forwards(s: &Setting, r: &Restrictions) -> Option<Restriction> {
    if r.forwarding == Some(false) {
        return restriction(
            "forwarding.enabled",
            Effect::Blocked,
            "your organisation has turned port forwarding off".into(),
        );
    }
    if r.non_loopback_bind != Some(false) {
        return None;
    }
    let open: Vec<String> =
        s.values.iter().filter(|v| binds_widely(v.first())).filter_map(|v| v.args.first()).cloned().collect();
    if open.is_empty() {
        return None;
    }
    let message = "your organisation only allows forwards on this computer's own addresses".to_string();
    restriction("forwarding.allow_non_loopback_bind", Effect::Narrowed(open), message)
}
