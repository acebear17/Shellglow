// SPDX-License-Identifier: GPL-3.0-only
//! File paths as the access rules see them: cleaned up, and checked against the built-in list of places
//! that hold passwords and keys.

use crate::{Error, Result};
use regex::Regex;
use std::sync::LazyLock;

/// A clean absolute path: `/` separators, no `.`, `..` or doubled `/`. A path with no starting point is
/// taken to be inside the home folder (`~/...`).
pub fn normalise(path: &str) -> Result<String> {
    if path.is_empty() || path.len() > 4096 {
        return Err(Error::Invalid("the path is empty or too long".into()));
    }
    if path.chars().any(char::is_control) {
        return Err(Error::Invalid("the path has control characters in it".into()));
    }
    let path = path.replace('\\', "/");
    let (root, rest) = split_root(&path);
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                // Above the home folder is somewhere we can't name.
                if parts.pop().is_none() && root.starts_with('~') {
                    return Err(Error::Invalid("the path climbs out of the home folder".into()));
                }
            }
            p => parts.push(p),
        }
    }
    let body = parts.join("/");
    Ok(if body.is_empty() {
        root
    } else if root.ends_with('/') {
        format!("{root}{body}")
    } else {
        format!("{root}/{body}")
    })
}

/// The starting point (`/`, `C:/`, `~`, `~joe`, `//server`) and what follows it.
fn split_root(path: &str) -> (String, &str) {
    if let Some(rest) = path.strip_prefix("//") {
        return match rest.split_once('/') {
            Some((server, rest)) if !matches!(server, "" | "." | "..") => (format!("//{server}"), rest),
            _ => ("/".into(), rest),
        };
    }
    if let Some(rest) = path.strip_prefix('/') {
        return ("/".into(), rest);
    }
    if path.starts_with('~') {
        return match path.split_once('/') {
            Some((home, rest)) => (home.to_string(), rest),
            None => (path.to_string(), ""),
        };
    }
    let mut c = path.chars();
    if let (Some(drive), Some(':')) = (c.next(), c.next())
        && drive.is_ascii_alphabetic()
    {
        let rest = path.get(2..).unwrap_or("");
        return (format!("{}:/", drive.to_ascii_uppercase()), rest);
    }
    ("~".into(), path)
}

/// A clean path as a POSIX system reads it: there `//var` is `/var`, where Windows reads a file server named
/// `var`. Refusals compare both, so neither reading slips past one.
pub fn as_posix(clean: &str) -> String {
    match clean.strip_prefix("//") {
        Some(rest) => format!("/{rest}"),
        None => clean.to_string(),
    }
}

/// Whether `path` is `prefix` or inside it. Both are cleaned up already.
pub fn within(path: &str, prefix: &str, ignore_case: bool) -> bool {
    let (path, prefix) = if ignore_case {
        (path.to_lowercase(), prefix.to_lowercase())
    } else {
        (path.to_string(), prefix.to_string())
    };
    // `/C:/x` and `C:/x` are the same place.
    let drive = |p: String| match p.strip_prefix('/') {
        Some(rest) if rest.get(1..2) == Some(":") => rest.to_string(),
        _ => p,
    };
    let (path, prefix) = (drive(path), drive(prefix));
    let prefix = prefix.trim_end_matches('/');
    path.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn compile(list: &[&str]) -> Vec<Regex> {
    list.iter().filter_map(|p| Regex::new(p).ok()).collect()
}

/// Matched against a lower-case path with `/` separators.
const SENSITIVE: &[&str] = &[
    r"(^|/)etc/(g?shadow|master\.passwd|spwd\.db|security/opasswd|sssd/|krb5\.keytab|ipsec\.secrets|ppp/(chap|pap)-secrets|wireguard/|openvpn/.*\.(key|ovpn)|ssl/private/|pki/.*/private/|letsencrypt/(archive|live)/.*privkey|networkmanager/system-connections/|sudoers)",
    r"(^|/)g?shadow-?$",
    r"ssh_host_\w+_key$",
    r"\.(kdbx?|pfx|p12|ppk|jks|keystore|keytab|agekey|ovpn|key|pvk|opvault|agilekeychain|1pif|keychain(-db)?)$",
    r"(^|/|[-_.])(priv(ate)?[-_]?)?key[-_.\w]*\.pem$",
    r"(^|/)privkey[^/]*$",
    r"(^|/)\.aws/(credentials|config|sso/|cli/cache)",
    r"(^|/)\.azure/",
    r"(^|/)(\.config/)?gcloud/",
    r"application_default_credentials\.json$",
    r"(^|/)\.kube/(config|cache)",
    r"(^|/)(etc/kubernetes/(admin|super-admin|kubelet|controller-manager|scheduler)\.conf|etc/kubernetes/pki/|etc/rancher/)",
    r"(^|/)\.docker/config\.json",
    r"(^|/)\.config/containers/auth\.json",
    r"(^|/)[._](netrc|pgpass|my\.cnf|mylogin\.cnf|git-credentials|npmrc|yarnrc\.yml|pypirc|vault-token|smbcredentials|s3cfg|boto|rclone\.conf|htpasswd|dockercfg|terraformrc|envrc)($|[^a-z])",
    r"(^|/)(\.config/)?git/credentials$",
    r"(^|/)\.(gnupg|password-store|pki|terraform\.d|chef|azure-devops)/",
    r"(^|/)\.config/(op|gh|hub|rclone|doctl|sops|age|passbolt|proton-pass-cli|go-passbolt-cli)(/|$)",
    r"(^|/)\.local/share/(keyrings|kwalletd|proton-pass-cli)/",
    r"(^|/)(logins\.json|key[34]\.db|signons\.sqlite|login data|web data|local state|cookies(\.sqlite|\.binarycookies)?)$",
    r"(^|/)\.env(\.[\w.-]+)?$",
    r"(^|/)\.(bash|zsh|sh|ash|python|node_repl|psql|mysql|sqlite|rediscli)_?history",
    r"(^|/)fish_history$",
    r"consolehost_history\.txt$",
    r"windows/(system32|sysnative)/config(/|$)",
    r"(^|/)(ntds\.dit|unattend\.xml|sysprep\.xml)$",
    r"microsoft/(credentials|protect|vault|windows hello|crypto)(/|$)",
    r"(^|/)proc/([0-9]+|self|thread-self)/(task/[0-9]+/)?(environ|mem|maps|root|cwd|fd|cmdline)",
    r"(^|/)(proc/kcore|dev/(k?mem|port|sd[a-z]|nvme|vd[a-z]|xvd[a-z]|mapper/|dm-))",
    r"(^|/)(var/)?run/secrets/",
    r"(^|/)var/lib/(kubelet/pods|docker/|sss/|samba/private|libvirt/secrets)",
    r"(^|/)(master\.key|\.master-key|credentials\.yml\.enc|wp-config\.php|\.vault[-_]pass(word)?(\.txt)?|secrets?\.(ya?ml|json|toml|env|txt|properties))$",
    r"(^|/)(passwords?|credentials?)(\.(txt|csv|json|xml|ya?ml|ini|docx?|xlsx?))?$",
    r"(^|/)shellglow/(mcp|vault|secrets)",
];

static SENSITIVE_RE: LazyLock<Vec<Regex>> = LazyLock::new(|| compile(SENSITIVE));

static SSH_DIR: LazyLock<Vec<Regex>> =
    LazyLock::new(|| compile(&[r"(?:^|/)(?:\.ssh|etc/ssh)/(?P<rest>.+)$"]));
static KEY_NAME: LazyLock<Vec<Regex>> =
    LazyLock::new(|| compile(&[r"(^|[^a-z0-9])id_(rsa|dsa|ecdsa|ed25519|ed448|xmss)(?P<rest>[\w.-]*)"]));

/// Places where a changed file could take over the account or the machine.
const PROTECTED: &[&str] = &[
    r"(^|/)\.ssh(/|$)",
    r"(^|/)etc/(passwd|group|g?shadow|sudoers|ssh/|pam\.d/|security/|ld\.so|cron|crontab|anacrontab|profile|bash\.bashrc|environment|systemd/|init\.d/|rc\.local|hosts\.(allow|deny)|doas\.conf|polkit)",
    r"(^|/)var/spool/(cron|at)",
    r"windows/system32(/|$)",
    r"start menu/programs/startup(/|$)",
];
static PROTECTED_RE: LazyLock<Vec<Regex>> = LazyLock::new(|| compile(PROTECTED));

/// Files that run by themselves when the person signs in: a person is asked first.
const STARTUP: &[&str] = &[
    r"(^|/)\.(bashrc|bash_profile|bash_login|bash_logout|profile|zshrc|zshenv|zprofile|zlogin|zlogout|cshrc|tcshrc|kshrc|inputrc|vimrc|exrc|gitconfig|tmux\.conf|screenrc|xprofile|xinitrc|xsessionrc|forward)$",
    r"(^|/)\.config/(autostart|systemd|fish|environment\.d|git)/",
    r"(^|/)\.(local/share/systemd|pam_environment)",
    r"profile\.ps1$",
    r"(^|/)(\.git/hooks|\.husky)/",
    r"(^|/)(usr/)?(local/)?s?bin/",
];
static STARTUP_RE: LazyLock<Vec<Regex>> = LazyLock::new(|| compile(STARTUP));

/// Lower case, `/` separators, `C:/` for `/C:/`, and without the endings Windows ignores (`name.`, `name `,
/// `name::$DATA`). Two paths that are one place on Windows fold to the same text.
pub fn folded(path: &str) -> String {
    let clean = normalise(path).unwrap_or_else(|_| path.replace('\\', "/"));
    let lower = clean.to_lowercase();
    let lower = match lower.strip_prefix('/') {
        Some(rest) if rest.get(1..2) == Some(":") => rest.to_string(),
        _ => lower,
    };
    let mut out: Vec<String> = Vec::new();
    for (i, part) in lower.split('/').enumerate() {
        let part = if i == 0 && part.len() == 2 && part.ends_with(':') {
            part
        } else {
            part.split(':').next().unwrap_or(part).trim_end_matches(['.', ' '])
        };
        out.push(part.to_string());
    }
    out.join("/")
}

/// Whether a path is written the way only Windows writes paths: a drive, `\`, or `/C:/` as file servers on
/// Windows give it.
fn looks_windows(path: &str) -> bool {
    let p = path.strip_prefix('/').unwrap_or(path);
    path.contains('\\') || p.get(1..2) == Some(":")
}

/// Whether a part of the path is a Windows short name such as `SSH~1` or `ID_ED2~1`: it stands for a name
/// that can't be seen, so it could be any of the sensitive ones.
pub fn has_short_name(path: &str) -> bool {
    folded(path).split('/').any(|p| {
        p.rsplit_once('~').is_some_and(|(a, b)| {
            !a.is_empty()
                && b.starts_with(|c: char| c.is_ascii_digit())
                && b.split('.').next().is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        })
    })
}

/// Whether reading this path could reveal a password or a private key.
pub fn is_sensitive(path: &str) -> bool {
    // A short name in a Windows path stands for a file we can't see the name of.
    (looks_windows(path) && has_short_name(path)) || text_is_sensitive(&folded(path))
}

/// Folders that hold keys, named as a whole (`mv ~/.kube /tmp/k`): what is inside can then be read under
/// another name. Matched against the end of a folded path.
const SECRET_FOLDERS: &[&str] = &[
    r"(^|/)\.(ssh|kube|gnupg|aws|azure|docker|password-store|pki|terraform\.d|chef|azure-devops|vault\.d)$",
    r"(^|/)\.config/(gcloud|op|gh|hub|rclone|doctl|sops|age|passbolt|proton-pass-cli|containers)$",
    r"(^|/)\.local/share/(keyrings|kwalletd)$",
    r"(^|/)etc/(ssh|kubernetes|kubernetes/pki|rancher|sssd|wireguard|openvpn|ssl/private|letsencrypt)$",
    r"(^|/)(var/)?run/secrets$",
    r"microsoft/(credentials|protect|vault|crypto)$",
];
static SECRET_FOLDERS_RE: LazyLock<Vec<Regex>> = LazyLock::new(|| compile(SECRET_FOLDERS));

/// Whether a word of a command names, as a whole, a folder that holds keys.
pub fn names_secret_folder(word: &str) -> bool {
    let lower = folded(word.trim_end_matches(['/', '\\']));
    SECRET_FOLDERS_RE.iter().any(|r| r.is_match(&lower))
}

fn harmless_ssh_file(name: &str) -> bool {
    if name.contains("..") {
        return false;
    }
    // What comes after a file name is only a guess at how words of a command belong together.
    let name = name.split('/').next().unwrap_or(name);
    name.ends_with(".pub")
        || ["config.d", "sshd_config.d", "ssh_config.d"].iter().any(|d| name.starts_with(d))
        || [
            "known_hosts",
            "known_hosts.old",
            "config",
            "authorized_keys",
            "authorized_keys2",
            "sshd_config",
            "ssh_config",
            "moduli",
        ]
        .contains(&name)
}

fn text_is_sensitive(lower: &str) -> bool {
    let rest = |c: &regex::Captures<'_>| c.name("rest").map_or(String::new(), |m| m.as_str().to_string());
    SENSITIVE_RE.iter().any(|r| r.is_match(lower))
        || SSH_DIR.iter().any(|r| r.captures(lower).is_some_and(|c| !harmless_ssh_file(&rest(&c))))
        || KEY_NAME.iter().any(|r| r.captures_iter(lower).any(|c| !rest(&c).ends_with(".pub")))
}

/// Paths a wildcard is tried against.
const SAMPLES: &[&str] = &[
    "/etc/shadow",
    "/etc/gshadow",
    "/etc/sudoers",
    "/etc/ssh/ssh_host_rsa_key",
    "/etc/ssh/ssh_host_ed25519_key",
    "~/.ssh/id_rsa",
    "~/.ssh/id_ed25519",
    "~/.ssh/id_ecdsa",
    "/root/.ssh/id_rsa",
    "/root/.ssh/id_ed25519",
    "/home/user/.ssh/id_rsa",
    "/home/user/.ssh/id_ed25519",
    ".ssh/id_rsa",
    ".ssh/id_ed25519",
    "~/.aws/credentials",
    "/root/.aws/credentials",
    "/home/user/.aws/credentials",
    ".aws/credentials",
    "~/.kube/config",
    "~/.netrc",
    "~/.pgpass",
    "~/.git-credentials",
    "~/.docker/config.json",
    "/proc/self/environ",
    "/proc/1/environ",
];

/// Whether a wildcard with a folder in it could name one of the sensitive places.
fn wildcard_hits(word: &str) -> bool {
    let word = word.replace('\\', "/").to_lowercase();
    if !word.contains(['*', '?', '[']) || !word.contains('/') {
        return false;
    }
    let own = SOMEONES_HOME
        .iter()
        .find_map(|r| r.find(&word))
        .and_then(|m| word.get(m.end()..))
        .map(|rest| format!("~/{rest}"));
    own.iter().chain(std::iter::once(&word)).any(|w| wildcard_matches(w))
}

/// Someone's home folder written out (`/home/joe/`, `/Users/joe/`, `C:\Users\joe\`, `~joe/`): a wildcard under it is
/// tried as under one's own.
static SOMEONES_HOME: LazyLock<Vec<Regex>> =
    LazyLock::new(|| compile(&[r"^(?:/?[a-z]:)?/(?:home|users)/[^/*?\[]+/", r"^~[^/*?\[]+/"]));

/// Whether a wildcard matches one of the sample sensitive places.
fn wildcard_matches(word: &str) -> bool {
    let mut pattern = String::from(r"\A");
    let mut it = word.chars();
    while let Some(c) = it.next() {
        match c {
            '*' => pattern.push_str(".*"),
            '?' => pattern.push('.'),
            '[' => {
                let _ = it.by_ref().find(|c| *c == ']');
                pattern.push('.');
            }
            c => pattern.push_str(&regex::escape(&c.to_string())),
        }
    }
    pattern.push_str(r"\z");
    Regex::new(&pattern).map_or(true, |r| SAMPLES.iter().any(|s| r.is_match(s)))
}

/// Whether a word of a command names a sensitive place, also when it is glued to something else
/// (`--file=/etc/shadow`, `@/etc/shadow`, `-f/etc/shadow`).
pub fn word_is_sensitive(word: &str) -> bool {
    let all = expand_braces(word);
    std::iter::once(word).chain(all.iter().map(String::as_str)).any(one_word_is_sensitive)
}

/// The most words a list in braces is read as; a longer one is only checked as written.
const MOST_BRACED: usize = 64;

/// What a word with `{a,b}` lists in it becomes in bash and zsh (`/etc/sha{dow,}` is `/etc/shadow /etc/sha`).
/// Lists inside lists are opened too, up to [`MOST_BRACED`] words; without a list, the word itself.
pub fn expand_braces(word: &str) -> Vec<String> {
    if !word.contains('{') || !word.contains(',') {
        return vec![word.to_string()];
    }
    let (mut open, mut done) = (vec![word.to_string()], Vec::new());
    let mut steps = 0;
    while let Some(w) = open.pop() {
        steps += 1;
        match brace_list(&w) {
            Some((head, items, tail))
                if steps <= MOST_BRACED && open.len() + done.len() + items.len() <= MOST_BRACED =>
            {
                open.extend(items.iter().map(|i| format!("{head}{i}{tail}")));
            }
            _ => done.push(w),
        }
    }
    done
}

/// The first `{a,b}` list in a word: what is before it, its items and what is after it.
fn brace_list(word: &str) -> Option<(&str, Vec<&str>, &str)> {
    let mut from = 0;
    while let Some(start) = word.get(from..)?.find('{').map(|i| i + from) {
        let (mut depth, mut cuts) = (0usize, vec![start + 1]);
        for (i, c) in word.char_indices().skip_while(|(i, _)| *i <= start) {
            match c {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                '}' => {
                    if cuts.len() > 1 {
                        cuts.push(i + 1);
                        let items = cuts
                            .windows(2)
                            .filter_map(|w| match w {
                                [a, b] => word.get(*a..b.saturating_sub(1)),
                                _ => None,
                            })
                            .collect();
                        return Some((word.get(..start)?, items, word.get(i + 1..)?));
                    }
                    break;
                }
                ',' if depth == 0 => cuts.push(i + 1),
                _ => {}
            }
        }
        from = start + 1;
    }
    None
}

fn one_word_is_sensitive(word: &str) -> bool {
    if is_sensitive(word) || wildcard_hits(word) {
        return true;
    }
    let slashed = word.replace('\\', "/");
    let mut starts: Vec<usize> = slashed
        .char_indices()
        .filter(|(_, c)| "=,:@\"'([{< >|;&".contains(*c))
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    starts.extend(slashed.find(['/', '~']));
    starts.into_iter().any(|i| {
        slashed.get(i..).is_some_and(|tail| {
            let tail = tail.split(['"', '\'', ')', ',', ' ']).next().unwrap_or("");
            !tail.is_empty() && (is_sensitive(tail) || wildcard_hits(tail))
        })
    })
}

/// Whether changing this path could take over the account or machine.
pub fn is_protected(path: &str) -> bool {
    let lower = folded(path);
    PROTECTED_RE.iter().any(|r| r.is_match(&lower))
}

/// Whether this file runs by itself later on.
pub fn is_startup(path: &str) -> bool {
    let lower = folded(path);
    STARTUP_RE.iter().any(|r| r.is_match(&lower))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(SENSITIVE_RE.len(), SENSITIVE.len());
        assert_eq!(PROTECTED_RE.len(), PROTECTED.len());
        assert_eq!(STARTUP_RE.len(), STARTUP.len());
        assert_eq!(SECRET_FOLDERS_RE.len(), SECRET_FOLDERS.len());
        assert_eq!((SSH_DIR.len(), KEY_NAME.len()), (1, 1));
    }

    #[test]
    fn paths_are_cleaned_up() {
        for (from, to) in [
            ("/a//b/./c/../d/", "/a/b/d"),
            ("/../../etc/passwd", "/etc/passwd"),
            ("notes.txt", "~/notes.txt"),
            ("~/a/../b", "~/b"),
            ("~joe/x", "~joe/x"),
            (r"c:\Users\joe\..\x", "C:/Users/x"),
            ("//server/share/../x", "//server/x"),
            ("//../etc/x", "/etc/x"),
            ("/", "/"),
            ("~", "~"),
        ] {
            assert_eq!(normalise(from).unwrap(), to, "{from}");
        }
        for bad in ["", "../x", "~/../root", "/a\0b", "/a\nb"] {
            assert!(normalise(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_file_server_path_is_also_read_as_posix_reads_it() {
        assert_eq!(as_posix(&normalise("//var/secret/x").unwrap()), "/var/secret/x");
        assert_eq!(as_posix("/var/x"), "/var/x");
        assert_eq!(as_posix("C:/x"), "C:/x");
    }

    #[test]
    fn prefixes_match_whole_folder_names() {
        assert!(within("/var/log/x", "/var/log", false));
        assert!(within("/var/log", "/var/log/", false));
        assert!(!within("/var/logs", "/var/log", false));
        assert!(within("/anything", "/", false));
        assert!(!within("/Var/log", "/var", false));
        assert!(within("/Var/log", "/var", true));
    }

    #[test]
    fn places_that_hold_secrets_are_known() {
        for p in [
            "/etc/shadow",
            "/etc/./shadow",
            "/etc/x/../shadow",
            "/etc//shadow",
            "//etc/shadow",
            "/ETC/SHADOW",
            "/etc/shadow-",
            "~/.ssh/id_rsa",
            "~/.ssh/id_ed25519",
            "/home/a/.ssh/work",
            "/root/.ssh/id_ecdsa_sk",
            "id_rsa",
            "/backup/id_rsa.bak",
            "/x/db.kdbx",
            "~/.aws/credentials",
            "~/.netrc",
            "~/.kube/config",
            "/etc/ssh/ssh_host_rsa_key",
            "/proc/self/environ",
            "/proc/1234/environ",
            "~/.gnupg/secring.gpg",
            "~/.password-store/a.gpg",
            "/app/.env",
            "/app/.env.production",
            "~/.bash_history",
            "/x/server.key",
            "/x/privkey.pem",
            "/x/private-key.pem",
            r"C:\Users\joe\.ssh\id_rsa",
            r"C:\Users\joe\.ssh\id_rsa::$DATA",
            r"C:\Users\joe\.ssh\id_rsa. .",
            r"C:\Users\joe\SSH~1\x",
            r"C:\Windows\System32\config\SAM",
            "/run/secrets/db",
            "~/.git-credentials",
            "~/.docker/config.json",
            "~/.config/op/config",
        ] {
            assert!(is_sensitive(p), "{p}");
        }
        for p in [
            "/etc/hosts",
            "/etc/ssh/sshd_config",
            "~/.ssh",
            "~/.ssh/known_hosts",
            "~/.ssh/config",
            "~/.ssh/id_rsa.pub",
            "/var/log/syslog",
            "/home/a/readme.md",
            "/x/cert.pem",
            "/etc/passwd",
            "/srv/monkey.txt",
        ] {
            assert!(!is_sensitive(p), "{p}");
        }
    }

    #[test]
    fn words_glued_to_options_and_wildcards_are_seen_through() {
        for w in [
            "--file=/etc/shadow",
            "@/etc/shadow",
            "-f/etc/shadow",
            "if=/etc/shadow",
            "file:///etc/shadow",
            "/etc/sha*",
            "/etc/?hadow",
            "/etc/shado[w]",
            "~/.s*/i*",
            "/home/*/.ssh/*",
            "user@host:/etc/shadow",
            "$HOME/.ssh/id_rsa",
            "~root/.ssh/id_rsa",
            "open('/etc/shadow')",
        ] {
            assert!(word_is_sensitive(w), "{w}");
        }
        for w in ["*.log", "/var/log/*.log", "-la", "--color=auto", "/etc/*.conf", "a|b", "/usr/bin/ls"] {
            assert!(!word_is_sensitive(w), "{w}");
        }
    }

    #[test]
    fn wildcards_in_anyones_home_folder_are_tried_like_in_ones_own() {
        for w in [
            "/home/joe/.ss?/id_r*",
            "/home/joe/.s*/i*",
            "/home/ana-maria/.aws/cred*",
            "/Users/joe/.ss?/id_e*",
            r"C:\Users\joe\.ss?\id_r*",
            "~joe/.ss?/id_r*",
            "/home/joe/.kube/con*",
            "/home/joe/.net?c",
        ] {
            assert!(word_is_sensitive(w), "{w}");
        }
        for w in ["/home/joe/*.log", "/home/joe/src/*.rs", "/Users/joe/Documents/*"] {
            assert!(!word_is_sensitive(w), "{w}");
        }
    }

    #[test]
    fn windows_short_names_are_seen_through_however_the_path_is_written() {
        for p in [
            r"SSH~1\ID_ED2~1",
            r"\Users\joe\SSH~1\ID_ED2~1",
            r"KUBE~1\config",
            "/C:/Users/joe/SSH~1/ID_ED2~1",
            "C:/Users/joe/SSH~1/x",
            "/C:/Users/joe/.ssh/id_rsa",
        ] {
            assert!(is_sensitive(p), "{p}");
        }
        // Elsewhere a `~1` is an ordinary name, or a git revision.
        for p in ["HEAD~1", "/srv/backup~1/x", "~/notes.~1~"] {
            assert!(!is_sensitive(p), "{p}");
        }
        assert!(has_short_name("SSH~1/ID_ED2~1") && has_short_name("x/ID_ED2~1.PUB"));
        assert!(!has_short_name("~/x") && !has_short_name("~joe/a~b"));
    }

    #[test]
    fn windows_endings_fold_away() {
        for (from, to) in [
            (r"C:\Data\private.\x", "c:/data/private/x"),
            (r"C:\Data\private::$INDEX_ALLOCATION\x", "c:/data/private/x"),
            (r"C:\Data\private \x", "c:/data/private/x"),
            ("/C:/Data/Private/x", "c:/data/private/x"),
        ] {
            assert_eq!(folded(from), to, "{from}");
        }
    }

    #[test]
    fn folders_that_hold_keys_are_known_by_name() {
        for w in ["/home/joe/.kube", "~/.ssh/", "~/.gnupg", ".aws", "/etc/ssh", r"C:\Users\joe\.ssh"] {
            assert!(names_secret_folder(w), "{w}");
        }
        for w in ["/tmp/k", "~/.ssh/config", "/srv/app", ".bashrc", "-r", "gh", "op", "docker", "ssh"] {
            assert!(!names_secret_folder(w), "{w}");
        }
    }

    #[test]
    fn files_that_grant_access_are_protected() {
        assert!(is_protected("~/.ssh/authorized_keys"));
        assert!(is_protected("/etc/sudoers.d/x"));
        assert!(is_protected("/etc/cron.d/x"));
        assert!(!is_protected("/srv/app/config.toml"));
        assert!(is_startup("~/.bashrc"));
        assert!(!is_startup("/srv/app/notes"));
    }
}
