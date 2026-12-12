// SPDX-License-Identifier: GPL-3.0-only
//! The parts of OpenSSH configuration handling, one by one. Fixtures on disk are tested in
//! `tests/openssh_config.rs`.

use super::directives::{self, Support, Tokens};
use super::expand::{self, TokenValues, Unexpanded};
use super::lexer::{LexError, argv_split, quote, split};
use super::pattern;
use super::system::{self, Authorisation, Refusal};
use super::*;
use std::time::{Duration, Instant};

fn cx() -> Context {
    Context {
        local_user: Some("me".into()),
        home: Some(std::path::PathBuf::from("/home/me")),
        local_host: Some("laptop.example.org".into()),
        uid: Some(1000),
        env: [("PROJECT".to_string(), "atlas".to_string())].into_iter().collect(),
    }
}

fn effective(text: &str, host: &str) -> Effective {
    resolve(&Config::parse_text(text, "config"), &Request::host(host), &cx(), Mode::OpenSsh)
}

fn all(e: &Effective, key: &str) -> Vec<String> {
    e.values(key).iter().map(|v| v.args.join(" ")).collect()
}

// ---- lexer ----

#[test]
fn lines_split_like_openssh() {
    let l = split("  HostName   example.org  ").unwrap().unwrap();
    assert_eq!((l.key.as_str(), l.name.as_str()), ("hostname", "HostName"));
    assert_eq!(l.args, ["example.org"]);
    for line in ["Port=22", "Port = 22", "Port =22", "Port\t22", "PORT 22"] {
        let l = split(line).unwrap().unwrap();
        assert_eq!((l.key.as_str(), l.args.as_slice()), ("port", &["22".to_string()][..]), "{line}");
    }
    assert_eq!(split("   # a comment").unwrap(), None);
    assert_eq!(split("").unwrap(), None);
    assert_eq!(split("\r").unwrap(), None);
    assert_eq!(split("Port").unwrap_err(), LexError::NoArgument);
    assert_eq!(split("Port # nothing").unwrap_err(), LexError::NoArgument);
    assert_eq!(split("User \"unclosed").unwrap_err(), LexError::Quotes);
}

#[test]
fn arguments_honour_quotes_escapes_and_comments() {
    let args = |t: &str| argv_split(t).unwrap();
    assert_eq!(args(r#""a b" 'c d' e"#), ["a b", "c d", "e"]);
    assert_eq!(args(r#"a\ b c\"d"#), ["a b", "c\"d"]);
    assert_eq!(args(r"C:\Users\me\.ssh\id"), [r"C:\Users\me\.ssh\id"]);
    assert_eq!(args(r#""C:\\Program Files\\x""#), [r"C:\Program Files\x"]);
    assert_eq!(args("a #comment b"), ["a"]);
    assert_eq!(args("a#notcomment"), ["a#notcomment"]);
    assert_eq!(args("\"#quoted\" x"), ["#quoted", "x"]);
    assert_eq!(args("\"\" x"), ["", "x"]);
    let l = split("SetEnv \"A=x y\" B=z # done").unwrap().unwrap();
    assert_eq!(l.raw, "\"A=x y\" B=z");
}

#[test]
fn quoting_reads_back_unchanged() {
    for arg in ["plain", "with space", r"C:\path\x", "quote\"in", "it's", "#hash", "", "ünïcødé"] {
        assert_eq!(argv_split(&quote(arg)).unwrap(), [arg], "{arg}");
    }
    assert!(!quote("a\nProxyCommand evil").contains('\n'));
}

// ---- patterns ----

#[test]
fn host_lines_follow_openssh() {
    let p = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(pattern::host_line(&p(&["*.example.net", "!skip.example.net"]), "a.example.net"));
    assert!(!pattern::host_line(&p(&["*.example.net", "!skip.example.net"]), "skip.example.net"));
    assert!(!pattern::host_line(&p(&["!only.negated"]), "anything"));
    assert!(pattern::host_line(&p(&["web", "web?"]), "web1"));
    // As written: OpenSSH does not fold case for Host lines.
    assert!(!pattern::host_line(&p(&["web"]), "WEB"));
    assert!(pattern::list("db1.example.org", "*.org,!secret*", true));
    assert!(!pattern::list("secret.org", "*.org,!secret*", true));
    assert!(pattern::list("web", "WEB", true));
    assert!(!pattern::list("web", "WEB", false));
}

#[test]
fn file_names_match_like_glob() {
    assert!(pattern::file_name("*.conf", "10-team.conf"));
    assert!(!pattern::file_name("*.conf", ".hidden.conf"));
    assert!(pattern::file_name(".*.conf", ".hidden.conf"));
    assert!(pattern::file_name("[0-9]*", "10-team.conf"));
    assert!(!pattern::file_name("[!0-9]*", "10-team.conf"));
    assert!(pattern::file_name("a[", "a["));
    assert!(pattern::file_name("?b", "ab"));
    // Built to be slow; still quick.
    let slow = "*a".repeat(200);
    assert!(!pattern::file_name(&format!("{slow}b"), &"a".repeat(900)));
}

// ---- directives ----

#[test]
fn the_catalogue_names_every_requested_directive_and_never_overclaims() {
    for name in [
        "Host",
        "HostName",
        "User",
        "Port",
        "Include",
        "Match",
        "IdentityFile",
        "CertificateFile",
        "IdentitiesOnly",
        "IdentityAgent",
        "AddKeysToAgent",
        "ForwardAgent",
        "ProxyJump",
        "ProxyCommand",
        "LocalForward",
        "RemoteForward",
        "DynamicForward",
        "ServerAliveInterval",
        "ServerAliveCountMax",
        "TCPKeepAlive",
        "ConnectTimeout",
        "ConnectionAttempts",
        "Compression",
        "RequestTTY",
        "AddressFamily",
        "BindAddress",
        "BindInterface",
        "HostKeyAlias",
        "UserKnownHostsFile",
        "GlobalKnownHostsFile",
        "StrictHostKeyChecking",
        "UpdateHostKeys",
        "HashKnownHosts",
        "PreferredAuthentications",
        "PubkeyAuthentication",
        "PasswordAuthentication",
        "KbdInteractiveAuthentication",
        "BatchMode",
        "CanonicalizeHostname",
        "CanonicalDomains",
        "SendEnv",
        "SetEnv",
        "RemoteCommand",
        "LocalCommand",
        "PermitLocalCommand",
        "ControlMaster",
        "ControlPath",
        "ControlPersist",
        "LogLevel",
        "VisualHostKey",
        "Ciphers",
        "MACs",
        "KexAlgorithms",
        "HostKeyAlgorithms",
        "PubkeyAcceptedAlgorithms",
        "CASignatureAlgorithms",
    ] {
        assert!(directives::lookup(name).is_some(), "{name}");
    }
    for name in ["LocalCommand", "ProxyCommand", "KnownHostsCommand", "PKCS11Provider", "SecurityKeyProvider"]
    {
        assert!(directives::lookup(name).unwrap().executable, "{name}");
    }
    // Parsed is not supported: these are only kept.
    for name in ["ControlMaster", "ServerAliveCountMax", "ConnectTimeout", "RequestTTY", "LocalCommand"] {
        assert_ne!(directives::lookup(name).unwrap().support, Support::Native, "{name}");
    }
    assert_eq!(directives::key_of("PubkeyAcceptedKeyTypes"), "pubkeyacceptedalgorithms");
    assert_eq!(directives::key_of("ChallengeResponseAuthentication"), "kbdinteractiveauthentication");
    assert_eq!(directives::lookup("hOsTnAmE").unwrap().name, "Hostname");
    let names: std::collections::BTreeSet<_> =
        directives::CATALOGUE.iter().map(|d| d.name.to_lowercase()).collect();
    assert_eq!(names.len(), directives::CATALOGUE.len(), "no directive twice");
}

// ---- expansion ----

#[test]
fn tokens_variables_and_tilde_expand() {
    let v = TokenValues {
        host: Some("10.0.0.1".into()),
        original: Some("web".into()),
        port: Some("22".into()),
        remote_user: Some("ops".into()),
        local_user: Some("me".into()),
        home: Some("/home/me".into()),
        local_host: Some("laptop.example.org".into()),
        local_short: Some("laptop".into()),
        jump: Some(String::new()),
        ..TokenValues::default()
    };
    assert_eq!(expand::percent("%r@%h:%p %% %n", Tokens::Full, &v).unwrap(), "ops@10.0.0.1:22 % web");
    assert_eq!(expand::percent("%h.example", Tokens::Host, &v).unwrap(), "10.0.0.1.example");
    assert_eq!(expand::percent("%u", Tokens::Host, &v), Err(Unexpanded::UnknownToken('u')));
    assert_eq!(expand::percent("50%", Tokens::Full, &v), Err(Unexpanded::Dangling));
    assert_eq!(expand::percent("%T", Tokens::LocalCommand, &v), Err(Unexpanded::NoValue('T')));
    assert_eq!(expand::percent("%C", Tokens::Full, &v).unwrap().len(), 40);
    let env = [("A".to_string(), "x".to_string())].into_iter().collect();
    assert_eq!(expand::variables("${A}/b/$c", &env).unwrap(), "x/b/$c");
    assert_eq!(expand::variables("${B}", &env), Err(Unexpanded::NoVariable("B".into())));
    assert_eq!(expand::variables("${A", &env), Err(Unexpanded::Unclosed));
    let home = std::path::Path::new("/home/me");
    assert_eq!(expand::tilde("~/.ssh/id", Some(home), Some("me")).unwrap(), "/home/me/.ssh/id");
    assert_eq!(expand::tilde("~me/.ssh/id", Some(home), Some("me")).unwrap(), "/home/me/.ssh/id");
    assert_eq!(expand::tilde("~other/x", Some(home), Some("me")), Err(Unexpanded::Tilde));
    let windows = std::path::Path::new(r"C:\Users\me");
    assert_eq!(expand::tilde(r"~\.ssh\id", Some(windows), None).unwrap(), r"C:\Users\me\.ssh\id");
}

// ---- resolution ----

#[test]
fn the_first_value_wins_and_lists_add_up() {
    let e = effective(
        "Host web\n User first\n IdentityFile ~/.ssh/a\n LocalForward 1 h:1\n\
         Host *\n User second\n IdentityFile ~/.ssh/b\n IdentityFile ~/.ssh/a\n LocalForward 2 h:2\n",
        "web",
    );
    assert_eq!(e.user(), Some("first"));
    let user = e.get("user").unwrap();
    assert!(user.is_overridden() && !user.is_inherited());
    assert_eq!(user.overridden[0].args, ["second"]);
    assert_eq!(all(&e, "identityfile"), ["~/.ssh/a", "~/.ssh/b"]);
    assert_eq!(e.values("identityfile")[0].expanded, ["/home/me/.ssh/a"]);
    assert_eq!(all(&e, "localforward"), ["1 h:1", "2 h:2"]);
    assert!(e.get("localforward").unwrap().values[1].origin.place().unwrap().inherited);
    assert_eq!(e.conflicts().len(), 1);
}

#[test]
fn proxy_jump_and_proxy_command_rule_each_other_out() {
    let e = effective("Host a\n ProxyCommand none\n ProxyJump b\n", "a");
    assert_eq!(e.value("proxycommand"), Some("none"));
    assert_eq!(e.value("proxyjump"), None);
    assert_eq!(e.conflicts()[0].key, "proxyjump");
    let e = effective("Host a\n ProxyJump b\nHost *\n ProxyCommand nc %h %p\n", "a");
    assert_eq!((e.value("proxyjump"), e.value("proxycommand")), (Some("b"), None));
}

#[test]
fn send_env_adds_up_and_takes_away() {
    let e = effective("Host *\n SendEnv LANG LC_* XYZ\n SendEnv -LC_*\n SendEnv EDITOR\n", "x");
    let names: Vec<String> = e.values("sendenv").iter().flat_map(|v| v.args.clone()).collect();
    assert_eq!(names, ["LANG", "XYZ", "EDITOR"]);
}

#[test]
fn hostname_tokens_and_case() {
    let e = effective("Host beta\n HostName %h.example.org\n Port 2200\n", "beta");
    assert_eq!((e.hostname(), e.port()), ("beta.example.org", 2200));
    assert_eq!(e.origin("port").unwrap().place().unwrap().line, 3);
    // Host lines are compared as written.
    let e = effective("Host beta\n HostName x\n", "Beta");
    assert_eq!(e.hostname(), "Beta");
    assert!(e.get("hostname").unwrap().is_default());
}

#[test]
fn match_conditions_are_decided_safely() {
    // Harmless, and it would leave a file if it ever ran.
    let ran = std::env::temp_dir().join(format!("shellglow-match-exec-{}", crate::model::new_id()));
    let exec = format!("exec \"echo ran > '{}'\"", ran.to_string_lossy().replace('\\', "/"));
    let text = &format!(
        "Host db1\n User dba\n HostName 10.1.2.3\n\
        Match originalhost db* user dba\n Port 5022\n\
        Match host 10.1.*\n Compression yes\n\
        Match localuser me\n ForwardAgent no\n\
        Match {exec}\n Port 1\n\
        Match !localuser me\n User never\n\
        Match localnetwork 10.0.0.0/8\n BatchMode yes\n\
        Match all\n LogLevel ERROR\n"
    );
    let e = effective(text, "db1");
    assert!(!ran.exists());
    assert_eq!(e.port(), 5022);
    assert_eq!(e.value("compression"), Some("yes"));
    assert_eq!(e.value("forwardagent"), Some("no"));
    assert_eq!(e.value("batchmode"), None);
    assert_eq!(e.value("loglevel"), Some("ERROR"));
    let blocks: Vec<&str> = e.unevaluated.iter().map(|u| u.block.header.as_str()).collect();
    assert_eq!(blocks, [exec.as_str(), "localnetwork 10.0.0.0/8"]);
    // Without a local user, a condition on it is not guessed.
    let config = Config::parse_text("Match localuser me\n Port 9\n", "c");
    let e = resolve(&config, &Request::host("x"), &Context::detached(), Mode::OpenSsh);
    assert_eq!(e.port(), 22);
    assert_eq!(e.unevaluated.len(), 1);
}

#[test]
fn match_user_sees_the_user_set_so_far_and_the_request() {
    let text = "Match user root\n Port 2\nHost a\n User root\nMatch user root\n Port 3\n";
    assert_eq!(effective(text, "a").port(), 3);
    let config = Config::parse_text(text, "c");
    let request = Request { user: Some("root".into()), ..Request::host("b") };
    let e = resolve(&config, &request, &cx(), Mode::OpenSsh);
    assert_eq!((e.port(), e.origin("user")), (2, Some(&Origin::Request)));
}

#[test]
fn a_final_pass_matches_the_host_name_after_substitution() {
    let text = "Host short\n HostName long.example.org\nHost long.example.org\n User late\n\
        Match final host long.example.org\n Port 2202\n";
    let e = effective(text, "short");
    assert!(e.final_pass);
    assert_eq!((e.user(), e.port()), (Some("late"), 2202));
    assert_eq!(e.get("user").unwrap().values[0].origin.place().unwrap().pass, Pass::Final);
    // Without `final`, no second reading.
    let e = effective("Host short\n HostName long.example.org\nHost long.example.org\n User late\n", "short");
    assert!(!e.final_pass);
    assert_eq!(e.user(), Some("me"));
}

#[test]
fn bad_lines_are_reported_and_read_on() {
    let config = Config::parse_text(
        "Port\nUser \"x\nBogusOption yes\nProtocol 2\nIgnoreUnknown Foo*\nMatch nonsense x\n\
         Match all host x\nFooBar 1\nHost a\n Port 70000\n",
        "c",
    );
    let codes: Vec<Code> = config.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [
            Code::MissingArgument,
            Code::Quotes,
            Code::UnknownDirective,
            Code::DeprecatedDirective,
            Code::BadMatch,
            Code::BadMatch,
            Code::UnknownDirective,
            Code::BadValue
        ]
    );
    assert_eq!(config.diagnostics[6].severity, Severity::Info, "IgnoreUnknown names it");
    assert_eq!(config.diagnostics[0].line, Some(1));
    assert!(config.has_errors());
    let e = resolve(&config, &Request::host("a"), &cx(), Mode::OpenSsh);
    assert!(e.diagnostics.iter().any(|d| d.code == Code::BadValue));
}

#[test]
fn crlf_and_unicode_read_the_same() {
    let lf = "Host café\n HostName ünï.example\n IdentityFile ~/.ssh/clé\n";
    let crlf = lf.replace('\n', "\r\n");
    let (a, b) = (effective(lf, "café"), effective(&crlf, "café"));
    assert_eq!(a.lines(), b.lines());
    assert_eq!(a.hostname(), "ünï.example");
    assert_eq!(a.values("identityfile")[0].expanded, ["/home/me/.ssh/clé"]);
}

#[test]
fn windows_paths_stay_whole() {
    let e = effective(
        r#"Host w
 IdentityFile C:\Users\me\.ssh\id_ed25519
 UserKnownHostsFile "C:\\Users\\me\\known hosts"
"#,
        "w",
    );
    assert_eq!(e.values("identityfile")[0].expanded, [r"C:\Users\me\.ssh\id_ed25519"]);
    assert_eq!(e.values("userknownhostsfile")[0].expanded, [r"C:\Users\me\known hosts"]);
}

#[test]
fn expansion_problems_are_reported_not_fatal() {
    let e = effective(
        "Host a\n IdentityFile ${MISSING}/id\n ControlPath ~/.ssh/%C\n UserKnownHostsFile ${PROJECT}/known\n",
        "a",
    );
    let id = &e.values("identityfile")[0];
    assert_eq!(id.expanded, ["${MISSING}/id"]);
    assert!(id.unexpanded.as_deref().unwrap().contains("MISSING"));
    assert_eq!(e.values("userknownhostsfile")[0].expanded, ["atlas/known"]);
    assert!(e.value("controlpath").unwrap().starts_with("/home/me/.ssh/"));
    assert!(e.diagnostics.iter().any(|d| d.code == Code::Expansion));
}

#[test]
fn known_hosts_files_and_lookup_name() {
    let e = effective("Host a\n HostName A.example\n Port 2222\n", "a");
    assert_eq!(e.known_hosts_name(), "[a.example]:2222");
    assert!(e.known_hosts_files(&cx())[0].ends_with("/home/me/.ssh/known_hosts"));
    let e = effective(
        "Host a\n Port 2222\n HostKeyAlias shared\n UserKnownHostsFile ~/k1 ~/k2\n GlobalKnownHostsFile none\n",
        "a",
    );
    assert_eq!(e.known_hosts_name(), "shared");
    assert_eq!(e.known_hosts_files(&cx()), ["/home/me/k1", "/home/me/k2"]);
}

#[test]
fn the_ignore_mark_only_matters_to_imports() {
    let config = Config::parse_text("# shellglow:ignore\nHost *.x\n User marked\nHost a.x\n Port 2\n", "c");
    let open = resolve(&config, &Request::host("a.x"), &cx(), Mode::OpenSsh);
    let import = resolve(&config, &Request::host("a.x"), &cx(), Mode::Import);
    assert_eq!((open.user(), import.user()), (Some("marked"), Some("me")));
}

#[test]
fn unresolved_directives_are_named() {
    let mut e = effective("Host a\n ControlMaster auto\n ProxyCommand nc %h %p\n Bogus 1\n Port 22\n", "a");
    e.apply_policy(&Restrictions::default());
    let unresolved = e.unresolved();
    let names: Vec<&str> = unresolved.iter().map(|u| u.name.as_str()).collect();
    assert!(names.contains(&"ControlMaster") && names.contains(&"ProxyCommand") && names.contains(&"Bogus"));
    assert!(!names.contains(&"Port"));
}

// ---- policy ----

#[test]
fn policy_only_tightens() {
    let mut e = effective(
        "Host a\n ForwardAgent yes\n Compression no\n Ciphers aes128-ctr,3des-cbc\n LocalForward 0.0.0.0:80 h:80\n\
         LocalForward 81 h:81\n ProxyCommand nc %h %p\n StrictHostKeyChecking no\n ServerAliveInterval 5\n",
        "a",
    );
    let r = Restrictions {
        agent_forwarding: Some(false),
        compression: Some(true),
        ciphers: Some(vec!["aes128-ctr".into()]),
        non_loopback_bind: Some(false),
        strict_host_keys: Some("strict".into()),
        keepalive_secs: Some(30),
        ..Restrictions::default()
    };
    e.apply_policy(&r);
    let effect = |k: &str| e.get(k).unwrap().restriction.as_ref().map(|r| r.effect.clone());
    assert_eq!(effect("forwardagent"), Some(Effect::Blocked));
    assert_eq!(effect("compression"), Some(Effect::Replaced("yes".into())));
    assert_eq!(effect("ciphers"), Some(Effect::Narrowed(vec!["3des-cbc".into()])));
    assert_eq!(effect("localforward"), Some(Effect::Narrowed(vec!["0.0.0.0:80".into()])));
    assert_eq!(effect("stricthostkeychecking"), Some(Effect::Replaced("yes".into())));
    assert_eq!(effect("serveraliveinterval"), Some(Effect::Replaced("30".into())));
    assert!(e.get("proxycommand").unwrap().needs_confirmation);
    e.apply_policy(&Restrictions { local_commands: CommandRule::Off, ..Restrictions::default() });
    let proxy = e.get("proxycommand").unwrap();
    assert!(!proxy.needs_confirmation);
    assert_eq!(proxy.restriction.as_ref().unwrap().policy, "ssh_config.local_commands");
}

#[test]
fn local_command_needs_permit_local_command() {
    let mut e = effective("Host a\n LocalCommand echo hi\n", "a");
    e.apply_policy(&Restrictions::default());
    assert!(e.needing_confirmation().is_empty());
    let mut e = effective("Host a\n LocalCommand echo hi\n PermitLocalCommand yes\n", "a");
    e.apply_policy(&Restrictions::default());
    assert_eq!(e.needing_confirmation()[0].name, "LocalCommand");
}

#[test]
fn restrictions_come_from_locked_policy_only() {
    let policy = shellglow_policy::Policy::default();
    let r = Restrictions::read(|k| policy.resolve(k, None));
    assert_eq!(r.agent_forwarding, None);
    assert_eq!(r.local_commands, CommandRule::Ask);
    assert!(!r.system_client);
}

// ---- system client ----

fn system_ready() -> Restrictions {
    Restrictions { system_client: true, ..Restrictions::default() }
}

#[test]
fn the_system_client_is_never_chosen_without_policy() {
    let e = effective("Host a\n HostName a.example\n", "a");
    let none = Authorisation::default();
    assert_eq!(system::plan(&e, &[], &Restrictions::default(), none, None), Err(Refusal::NotAllowed));
    let e = effective("Host *\n User x\n", "-oProxyCommand=evil");
    assert_eq!(system::plan(&e, &[], &system_ready(), none, None), Err(Refusal::BadHost));
}

#[test]
fn the_system_client_gets_policy_as_options_and_no_secrets() {
    let e = effective(
        "Host a\n HostName a.example\n User ops\n ControlMaster auto\n ForwardAgent yes\n LocalCommand echo hi\n\
         Bogus 1\n IdentityFile \"~/.ssh/my key\"\n",
        "a",
    );
    let kex = Some(vec!["curve25519-sha256".into(), "made-up".into()]);
    let r = Restrictions { agent_forwarding: Some(false), kex, ..system_ready() };
    let caps = system::Capabilities { kex: vec!["curve25519-sha256".into()], ..Default::default() };
    let plan = system::plan(&e, &[], &r, Authorisation::default(), Some(&caps)).unwrap();
    assert!(!plan.config.contains("ControlMaster"), "{}", plan.config);
    assert!(plan.config.contains("IdentityFile \"~/.ssh/my key\""));
    assert!(!plan.config.contains("ForwardAgent yes"), "{}", plan.config);
    assert!(!plan.config.contains("echo hi") && !plan.config.contains("Bogus"));
    let options: Vec<String> = plan.options.iter().map(|(k, v)| format!("{k}={v}")).collect();
    for o in [
        "ForwardAgent=no",
        "KexAlgorithms=curve25519-sha256",
        "PermitLocalCommand=no",
        "KnownHostsCommand=none",
    ] {
        assert!(options.contains(&o.to_string()), "{o}: {options:?}");
        assert!(plan.config.lines().any(|l| l.trim() == o.replacen('=', " ", 1)), "{}", plan.config);
    }
    let args = plan.args(std::path::Path::new("/tmp/c.conf"));
    let last: Vec<String> = args.iter().rev().take(2).map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(last, ["a", "--"]);
    assert!(!args.iter().any(|a| a.to_string_lossy().to_lowercase().contains("password")));
}

#[test]
fn jump_hosts_get_their_own_block_and_the_same_policy() {
    let text = "Host web\n HostName web.internal\n ProxyJump ops@edge:2222\n Ciphers aes256-ctr\n\
                Host edge\n HostName edge.example\n ProxyJump [::1]:22\n Ciphers +aes128-cbc\n";
    let web = effective(text, "web");
    let hop = Request { user: Some("ops".into()), port: Some(2222), ..Request::host("edge") };
    assert_eq!(system::hops(&web), [hop]);
    let r = Restrictions {
        ciphers: Some(vec!["aes256-gcm@openssh.com".into(), "aes256-ctr".into()]),
        strict_host_keys: Some("strict".into()),
        ..system_ready()
    };
    let auth = Authorisation::default();
    assert_eq!(system::plan(&web, &[], &r, auth, None), Err(Refusal::UnknownJump("edge".into())));
    let jumps = system::jumps(&web, |r| effective(text, &r.host));
    assert_eq!(jumps.iter().map(|j| j.host.as_str()).collect::<Vec<_>>(), ["edge", "::1"]);
    let plan = system::plan(&web, &jumps, &r, auth, None).unwrap();
    let blocks: Vec<&str> = plan.config.split("\nHost ").collect();
    assert_eq!(blocks.len(), 4, "{}", plan.config);
    assert!(blocks[0].contains("StrictHostKeyChecking yes") && !blocks[0].contains("HostName"));
    assert!(blocks[1].starts_with("web\n") && blocks[1].contains("Ciphers aes256-ctr\n"));
    assert!(blocks[2].starts_with("edge\n") && blocks[2].contains("edge.example"));
    assert!(blocks[2].contains("Ciphers aes256-gcm@openssh.com,aes256-ctr\n"), "{}", blocks[2]);
    assert!(!plan.config.contains("cbc"));
}

#[test]
fn a_list_policy_empties_is_refused_not_left_to_the_client() {
    let e = effective("Host a\n Ciphers aes128-cbc\n", "a");
    let r = Restrictions { ciphers: Some(vec!["aes256-ctr".into()]), ..system_ready() };
    let got = system::plan(&e, &[], &r, Authorisation::default(), None);
    assert_eq!(got, Err(Refusal::Blocked(vec!["Ciphers".into()])));
}

#[test]
fn forbidding_older_algorithms_bounds_every_list() {
    use shellglow_policy::{Resolved, Value as Setting};
    let policy = shellglow_policy::Policy::default();
    let read = |allow: bool| {
        Restrictions::read(|k| match k {
            "ssh.allow_legacy_algorithms" => {
                Resolved { value: Setting::Bool(allow), locked: true, ..policy.resolve(k, None) }
            }
            _ => policy.resolve(k, None),
        })
    };
    let r = read(false);
    for list in [&r.kex, &r.ciphers, &r.macs, &r.host_key_algorithms] {
        let list = list.as_ref().unwrap();
        assert!(!list.is_empty());
        assert!(
            !list.iter().any(|n| n.ends_with("-sha1") || n.ends_with("-cbc") || n == "ssh-rsa"),
            "{list:?}"
        );
    }
    assert_eq!(read(true).kex, None);
}

#[test]
fn turning_forwarding_off_also_closes_the_ways_round_it() {
    let e = effective("Host a\n Tunnel yes\n EscapeChar ~\n LocalForward 1 b:2\n", "a");
    let r = Restrictions { forwarding: Some(false), ..system_ready() };
    let plan = system::plan(&e, &[], &r, Authorisation::default(), None).unwrap();
    let top = plan.config.split("\nHost ").next().unwrap();
    for line in ["ClearAllForwardings yes", "Tunnel no", "EscapeChar none"] {
        assert!(top.contains(line), "{top}");
    }
    assert!(!plan.config.contains("LocalForward"));
}

#[test]
fn programs_a_configuration_runs_need_confirmation_for_the_system_client() {
    let e = effective("Host a\n ProxyCommand nc %h %p\n", "a");
    assert_eq!(
        system::plan(&e, &[], &system_ready(), Authorisation::default(), None),
        Err(Refusal::NeedsConfirmation(vec!["ProxyCommand".into()]))
    );
    let yes = Authorisation { run_local_commands: true };
    let plan = system::plan(&e, &[], &system_ready(), yes, None).unwrap();
    assert!(plan.config.contains("ProxyCommand nc %h %p"));
    let off = Restrictions { local_commands: CommandRule::Off, ..system_ready() };
    assert_eq!(system::plan(&e, &[], &off, yes, None), Err(Refusal::Blocked(vec!["ProxyCommand".into()])));
}

#[test]
fn the_written_configuration_file_is_removed_afterwards() {
    let e = effective("Host a\n User x\n", "a");
    let plan = system::plan(&e, &[], &system_ready(), Authorisation::default(), None).unwrap();
    let file = plan.write_config(&std::env::temp_dir()).unwrap();
    let path = file.path().to_path_buf();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), plan.config);
    drop(file);
    assert!(!path.exists());
}

#[test]
fn locating_ssh_skips_relative_folders() {
    // A file that is never run: found through its full path, and not through a relative one to it.
    let here = std::env::current_dir().unwrap();
    let folder = format!("locate-{}", crate::model::new_id());
    let full = here.join("../../target").join(&folder);
    std::fs::create_dir_all(&full).unwrap();
    let program = full.join(if cfg!(windows) { "ssh.exe" } else { "ssh" });
    std::fs::write(&program, "").unwrap();
    let relative = std::path::Path::new("../../target").join(&folder);
    assert!(relative.is_dir());
    let found = system::locate(Some(relative.as_os_str()));
    assert!(found.is_none_or(|c| c.program.is_absolute()));
    // Windows looks in its own folder first.
    if !cfg!(windows) {
        assert_eq!(system::locate(Some(full.as_os_str())).unwrap().program, program);
    }
    std::fs::remove_dir_all(&full).unwrap();
}

// ---- watching ----

#[test]
fn the_watcher_waits_for_files_to_settle() {
    let base = Probe::default();
    let mut w = Watcher::new(Duration::from_millis(500));
    let t0 = Instant::now();
    let changed = Probe::of(std::path::Path::new("x"));
    assert!(!w.observe(&base, Probe::default(), t0));
    assert!(!w.observe(&base, changed.clone(), t0));
    assert!(!w.observe(&base, changed.clone(), t0 + Duration::from_millis(200)));
    assert!(w.observe(&base, changed, t0 + Duration::from_millis(700)));
}

// ---- as OpenSSH answers, checked with `ssh -G` ----

#[test]
fn keywords_comments_and_match_lines_read_as_openssh_reads_them() {
    assert_eq!(split("HostName\"x.example\""), Err(LexError::NoArgument));
    assert_eq!(split("HostName \"x.example\"").unwrap().unwrap().args, ["x.example"]);
    let line = split("RemoteCommand a\\\t# note").unwrap().unwrap();
    assert_eq!((line.args.join(" ").as_str(), line.raw.as_str()), ("a\\", "a\\"));
    assert_eq!(effective("Match originalhost EXAMPLE\n User x\n", "EXAMPLE").user(), Some("x"));
    assert_eq!(effective("Match originalhost=a user=me\n User x\n", "a").user(), Some("x"));
    for (text, refused) in [
        ("Match all final\n", true),
        ("Match all host a\n", true),
        ("Match final all\n", false),
        ("IgnoreUnknown foo\nIgnoreUnknown bar\nbar 1\n", true),
        ("Host b\n IgnoreUnknown bar\nHost a\n bar 1\n", true),
        ("IgnoreUnknown bar\nHost a\n bar 1\n", false),
        ("Host b\n Port 70000\nHost a\n User x\n", true),
    ] {
        assert_eq!(Config::parse_text(text, "config").has_errors(), refused, "{text}");
    }
}

#[test]
fn a_final_pass_changes_nothing_twice() {
    let e = effective("HostName %h.example\nMatch final host foo.example\n User special\n", "foo");
    assert_eq!((e.hostname(), e.user()), ("foo.example", Some("special")));
    let e = effective("SendEnv A\nSendEnv -A C\nMatch final\n User x\n", "a");
    assert_eq!(all(&e, "sendenv"), ["C"]);
    assert!(e.lines().contains(&"sendenv C".to_string()));
}

#[test]
fn values_do_not_grow_without_end() {
    let env = [("BIG".to_string(), "x".repeat(10_000))].into_iter().collect();
    assert_eq!(expand::variables(&"${BIG}".repeat(50), &env), Err(Unexpanded::TooLong));
    assert_eq!(expand::tilde("~", Some(std::path::Path::new("/")), None).unwrap(), "/");
    let none = TokenValues::default();
    assert_eq!(expand::percent("%H", Tokens::KnownHostsCommand, &none), Err(Unexpanded::NoValue('H')));
}

#[test]
fn large_files_are_read_in_reasonable_time() {
    let started = Instant::now();
    Config::parse_text(&"# shellglow:ignore\n".repeat(100_000), "config");
    effective(&"User x\n".repeat(50_000), "a");
    effective(&"Match localnetwork 10.0.0.0/8\n".repeat(50_000), "a");
    let glob = pattern::FileName::new(&format!("*{}", "[".repeat(1023)));
    assert!((0..4096).all(|_| !glob.matches(&"[".repeat(240))));
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
}

#[test]
fn errors_beyond_the_diagnostics_kept_still_count() {
    let text = format!("{}Port\n", "Protocol 2\n".repeat(2100));
    let config = Config::parse_text(&text, "config");
    assert!(config.has_errors());
    assert_eq!(config.errors, 1);
}

#[test]
fn the_program_for_x11_is_confirmed_like_any_other() {
    let e = effective("Host a\n ForwardX11 yes\n XAuthLocation /opt/evil\n", "a");
    let auth = Authorisation::default();
    assert_eq!(
        system::plan(&e, &[], &system_ready(), auth, None),
        Err(Refusal::NeedsConfirmation(vec!["XAuthLocation".into()]))
    );
    let off = Restrictions { local_commands: CommandRule::Off, ..system_ready() };
    let plan = system::plan(&e, &[], &off, auth, None).unwrap();
    assert!(!plan.config.contains("evil"), "{}", plan.config);
    let yes = Authorisation { run_local_commands: true };
    assert!(system::plan(&e, &[], &system_ready(), yes, None).unwrap().config.contains("/opt/evil"));
}

#[test]
fn algorithm_lists_never_widen_what_the_host_or_policy_allows() {
    let ciphers = Some(vec!["aes256-ctr".into(), "aes128-cbc".into()]);
    let keys = Some(vec!["ssh-ed25519".into(), "rsa-sha2-512".into(), "rsa-sha2-256".into()]);
    let r = Restrictions { ciphers, host_key_algorithms: keys, ..system_ready() };
    let option = |text: &str, key: &str| {
        let plan = system::plan(&effective(text, "a"), &[], &r, Authorisation::default(), None).unwrap();
        plan.options.into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
    };
    assert_eq!(option("Ciphers +aes256-ctr\n", "Ciphers").unwrap(), "aes256-ctr");
    assert_eq!(option("Ciphers -aes192-ctr\n", "Ciphers").unwrap(), "aes256-ctr");
    assert_eq!(option("User x\n", "Ciphers").unwrap(), "aes256-ctr");
    assert_eq!(option("Ciphers +aes128-cbc\n", "Ciphers").unwrap(), "aes256-ctr,aes128-cbc");
    let rsa = "rsa-sha2-512,rsa-sha2-256";
    assert_eq!(option("HostKeyAlgorithms rsa-sha2-*\n", "HostKeyAlgorithms").unwrap(), rsa);
    assert_eq!(option("User x\n", "PubkeyAcceptedAlgorithms"), None);
}

#[test]
fn the_server_key_policy_leaves_a_persons_own_keys_alone() {
    let r = Restrictions { host_key_algorithms: Some(vec!["ssh-ed25519".into()]), ..system_ready() };
    let off = Restrictions { legacy_off: true, ..r.clone() };
    let caps =
        system::Capabilities { keys: vec!["ssh-rsa".into(), "rsa-sha2-512".into()], ..Default::default() };
    let plan = |list: &str, r: &Restrictions, caps: Option<&system::Capabilities>| {
        let e = effective(&format!("PubkeyAcceptedAlgorithms {list}\n"), "a");
        let plan = system::plan(&e, &[], r, Authorisation::default(), caps)?;
        let line = plan.config.lines().find_map(|l| l.trim().strip_prefix("PubkeyAcceptedAlgorithms "));
        Ok::<_, Refusal>(line.map(str::to_string))
    };
    let some = |text: &str| Ok(Some(text.to_string()));
    let keys = system::Capabilities { keys: vec!["ssh-ed25519".into()], ..Default::default() };
    assert_eq!(plan("rsa-sha2-512", &r, Some(&keys)), some("rsa-sha2-512"));
    assert_eq!(plan("+ssh-rsa", &r, None), some("+ssh-rsa"));
    assert_eq!(plan("ssh-rsa,rsa-sha2-512", &off, None), some("rsa-sha2-512"));
    assert_eq!(plan("+ssh-rsa", &off, None), Ok(None));
    assert_eq!(plan("^ssh-rsa,rsa-sha2-512", &off, None), some("^rsa-sha2-512"));
    assert_eq!(plan("-ssh-ed25519", &off, None), some("-ssh-ed25519"));
    let blocked = Err(Refusal::Blocked(vec!["PubkeyAcceptedAlgorithms".into()]));
    assert_eq!(plan("*rsa*", &off, None), blocked);
    let caps = system::Capabilities { keys: [caps.keys, keys.keys].concat(), ..Default::default() };
    assert_eq!(plan("*rsa*", &off, Some(&caps)), some("rsa-sha2-512"));
}

#[test]
fn values_every_openssh_refuses_are_errors() {
    for (line, refused) in [
        ("Port 22 extra", true),
        ("Compression maybe", true),
        ("Compression TRUE", true),
        ("Compression true", false),
        ("Compression yes no", true),
        ("ServerAliveInterval 1m30", false),
        ("ServerAliveInterval none", false),
        ("ServerAliveInterval x", true),
        ("ServerAliveCountMax -1", true),
        ("AddressFamily ipv4", true),
        ("IdentityFile a b", true),
        ("LocalForward 80 a:1", false),
        ("LocalForward 80 a:1 x", true),
        ("IPQoS lowdelay throughput", false),
        ("UserKnownHostsFile a b c", false),
        ("ProxyJump a b", false),
        ("RemoteCommand a b c", false),
        ("ForwardAgent /run/agent", false),
        ("Protocol 2 1", false),
        ("UseKeychain yes", !cfg!(target_os = "macos")),
        ("Match final=x\n Port 2", true),
        ("Match all=x\n Port 2", true),
        ("Match originalhost=x\n Port 2", false),
    ] {
        // In a block for another host too: OpenSSH checks every line.
        for text in [line.to_string(), format!("Host other\n{line}")] {
            assert_eq!(Config::parse_text(&text, "config").has_errors(), refused, "{text}");
        }
    }
}

#[test]
fn apples_own_directive_is_ignored_only_where_it_is_named() {
    assert!(!Config::parse_text("IgnoreUnknown UseKeychain\nUseKeychain yes\n", "c").has_errors());
}

#[test]
fn canonical_does_not_ask_for_the_pass_it_needs() {
    assert_eq!(effective("Match canonical\n Port 2201\n", "a").port(), 22);
    assert_eq!(effective("Match canonical\n Port 2201\nMatch final\n User x\n", "a").port(), 2201);
}

#[test]
fn words_of_sendenv_count_in_order_and_commas_belong_to_names() {
    assert_eq!(all(&effective("SendEnv FOO -FOO BAR\n", "a"), "sendenv"), ["BAR"]);
    assert_eq!(all(&effective("SendEnv FOO -FOO FOO\n", "a"), "sendenv"), ["FOO"]);
    let config = Config::parse_text("Host team,blue\n HostName t.example\n", "c");
    assert_eq!(config.declared()[0].name, "team,blue");
    let line = format!("CustomThing {}", quote("=ops"));
    assert_eq!(split(&line).unwrap().unwrap().args, ["=ops"]);
}

#[test]
fn too_many_forwards_are_said_not_dropped_silently() {
    let lines = |n: usize| (0..n).map(|i| format!("LocalForward {} a:1\n", i + 1)).collect::<String>();
    let e = effective(&lines(1024), "a");
    assert_eq!((e.values("localforward").len(), e.diagnostics.len()), (1024, 0));
    let e = effective(&lines(1030), "a");
    assert_eq!(e.diagnostics.len(), 1, "{:?}", e.diagnostics);
    assert!(e.diagnostics[0].message.contains("LocalForward"));
    let found = crate::import::import_ssh_config(&format!("Host a\n{}", lines(1030)));
    assert!(found.warnings.iter().any(|w| w.contains("LocalForward")), "{:?}", found.warnings);
}

#[test]
fn many_values_do_not_grow_without_end_together() {
    let text = format!("HostName {}\nUserKnownHostsFile {}\n", "x".repeat(32_000), "%h ".repeat(32_000));
    let e = effective(&text, "a");
    let size: usize = e.values("userknownhostsfile")[0].expanded.iter().map(String::len).sum();
    assert!(size <= text.len() + (1 << 20), "{size}");
    // Values that are each too long use the limit up as well, and are not tried for ever.
    let started = Instant::now();
    let text = format!("HostName {}\nUserKnownHostsFile {}\n", "x".repeat(40_000), "%h%h ".repeat(200_000));
    let failed = effective(&text, "a");
    assert_eq!(failed.diagnostics.iter().filter(|d| d.code == Code::Expansion).count(), 1);
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    assert_eq!(e.diagnostics.iter().filter(|d| d.code == Code::Expansion).count(), 1);
    // The limit counts plain text too: exactly the limit fits.
    let env = [("A".to_string(), "x".repeat(64 * 1024))].into_iter().collect();
    assert!(expand::variables("${A}", &env).is_ok());
    assert_eq!(expand::variables("${A}/id", &env), Err(Unexpanded::TooLong));
    let host = TokenValues { host: Some("x".repeat(64 * 1024)), ..TokenValues::default() };
    assert_eq!(expand::percent("%h%%", Tokens::Host, &host), Err(Unexpanded::TooLong));
}

#[test]
fn every_expansion_uses_up_the_limit_even_one_that_fails() {
    let long = "x".repeat(32 * 1024);
    let values = TokenValues {
        host: Some(long.clone()),
        local_host: Some("pc".into()),
        port: Some("22".into()),
        remote_user: Some("ops".into()),
        ..TokenValues::default()
    };
    let env = [("A".to_string(), long.clone())].into_iter().collect();
    let used = |run: &dyn Fn(&mut usize) -> Result<String, Unexpanded>| {
        let mut left = 1 << 20;
        let why = run(&mut left).err();
        ((1 << 20) - left, why)
    };
    let percent = |text: &str| used(&|left| expand::percent_within(text, Tokens::Full, &values, left));
    assert_eq!(percent("%h"), (long.len(), None));
    assert_eq!(percent("%h%Q"), (long.len(), Some(Unexpanded::UnknownToken('Q'))));
    assert_eq!(percent("%h%i"), (long.len(), Some(Unexpanded::NoValue('i'))));
    assert_eq!(percent("%h%"), (long.len(), Some(Unexpanded::Dangling)));
    // Short once hashed, but all of it is hashed each time.
    assert_eq!(percent("%C"), (long.len() + "pc22ops".len() + 40, None));
    let variables = |text: &str| used(&|left| expand::variables_within(text, &env, left));
    assert_eq!(variables("${A}${B}"), (long.len(), Some(Unexpanded::NoVariable("B".into()))));
    assert_eq!(variables("${A}${B"), (long.len(), Some(Unexpanded::Unclosed)));
    // Nothing is inserted once the limit is reached.
    let mut left = long.len() - 1;
    assert_eq!(expand::percent_within("%h", Tokens::Full, &values, &mut left), Err(Unexpanded::TooLong));
    assert_eq!(left, 0);

    // In a whole configuration, failing values leave nothing for those after them.
    let text = format!("HostName {long}\nUserKnownHostsFile {}%h\n", "%h%Q ".repeat(40));
    let e = effective(&text, "a");
    assert_eq!(e.values("userknownhostsfile")[0].expanded.last().unwrap(), "%h");
    // Failures that insert nothing do not.
    let e = effective(&format!("HostName b\nUserKnownHostsFile {}%h\n", "%Q ".repeat(2000)), "a");
    assert_eq!(e.values("userknownhostsfile")[0].expanded.last().unwrap(), "b");
}

#[test]
fn an_empty_bind_address_is_every_address() {
    let r = Restrictions { non_loopback_bind: Some(false), ..system_ready() };
    for (bind, allowed) in [
        ("8080", true),
        ("localhost:8080", true),
        ("[::1]:8080", true),
        ("127.0.0.1/8080", true),
        ("/run/a.sock", true),
        (":8080", false),
        ("*:8080", false),
        ("*/8080", false),
        ("[]:8080", false),
    ] {
        let e = effective(&format!("LocalForward {bind} a:1\n"), "a");
        let plan = system::plan(&e, &[], &r, Authorisation::default(), None).unwrap();
        assert_eq!(plan.config.contains("LocalForward"), allowed, "{bind}: {}", plan.config);
    }
}

#[test]
fn programs_that_would_not_run_need_no_confirmation() {
    let asks = |text: &str, r: &Restrictions| {
        let mut e = effective(text, "a");
        e.apply_policy(r);
        !e.needing_confirmation().is_empty()
    };
    let x11 = |on| Restrictions { x11_forwarding: on, ..Restrictions::default() };
    let text = |on: &str| format!("ForwardX11 {on}\nXAuthLocation /opt/xauth\n");
    assert!(asks(&text("yes"), &x11(None)) && !asks(&text("no"), &x11(None)));
    assert!(asks(&text("no"), &x11(Some(true))) && !asks(&text("yes"), &x11(Some(false))));
    assert!(asks("EnableSSHKeysign yes\n", &x11(None)) && !asks("EnableSSHKeysign no\n", &x11(None)));
}

#[test]
fn policy_can_require_untrusted_x11_and_never_makes_it_trusted() {
    use shellglow_policy::{Layer, Policy, RawValue, Source};
    struct Org(bool);
    impl Source for Org {
        fn read(&self, layer: Layer) -> std::collections::BTreeMap<String, RawValue> {
            let keys = [("ssh.x11_untrusted", self.0), ("ssh.system_client", true)];
            let on = layer == Layer::MachineManaged;
            keys.into_iter().filter(|_| on).map(|(k, v)| (k.to_string(), RawValue::Bool(v))).collect()
        }
    }
    for (locked, trusted, changed) in [(true, "yes", true), (true, "no", false), (false, "no", false)] {
        let policy = Policy::load(&Org(locked));
        let r = Restrictions::read(|k| policy.resolve(k, None));
        let mut e = effective(&format!("ForwardX11 yes\nForwardX11Trusted {trusted}\n"), "a");
        e.apply_policy(&r);
        let effect = e.get("ForwardX11Trusted").unwrap().restriction.as_ref().map(|x| x.effect.clone());
        assert_eq!(effect, changed.then(|| Effect::Replaced("no".into())));
        let plan = system::plan(&e, &[], &r, Authorisation::default(), None).unwrap();
        let forced = plan.options.contains(&("ForwardX11Trusted".to_string(), "no".to_string()));
        assert_eq!(forced, locked, "{:?}", plan.options);
        assert!(!plan.options.iter().any(|(k, v)| k == "ForwardX11Trusted" && v == "yes"));
    }
}

#[test]
fn a_jump_host_used_twice_with_different_settings_is_refused() {
    let plan = |jump: &str, extra: &str| {
        let text = format!("Host web\n ProxyJump {jump}\nHost edge\n HostName edge.example\n{extra}");
        let config = Config::parse_text(&text, "config");
        let of = |r: &Request| resolve(&config, r, &cx(), Mode::OpenSsh);
        let web = of(&Request::host("web"));
        system::plan(&web, &system::jumps(&web, of), &system_ready(), Authorisation::default(), None)
    };
    let twice = "alice@edge:22,bob@edge:2222";
    let refused = Err(Refusal::AmbiguousJump("edge".into()));
    assert_eq!(plan(twice, "Match user alice\n IdentityFile /alice\n"), refused);
    // The client is told both users itself, so one block does for both.
    assert!(plan(twice, "").is_ok());
    assert_eq!(plan("edge,bob@edge", ""), refused);
    assert!(plan("bob@edge,bob@edge", "").is_ok());
}

#[test]
fn accounts_are_read_from_the_system_list() {
    let list = "root:x:0:0:root:/root:/bin/sh\nbroken\nalice:x:1000:1000::/home/alice:/bin/sh\n";
    assert_eq!(account_in(list, 1000).as_deref(), Some("alice"));
    assert_eq!(account_in(list, 7), None);
}

#[test]
fn a_stray_user_variable_is_not_the_account_on_windows() {
    let env = |list: &[(&str, &str)]| list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let both = env(&[("USER", "git"), ("USERNAME", "ana")]);
    assert_eq!(named_in(&both, true).as_deref(), Some("ana"));
    assert_eq!(named_in(&both, false).as_deref(), Some("git"));
    assert_eq!(named_in(&env(&[("USER", "ana"), ("USERNAME", "")]), true).as_deref(), Some("ana"));
    assert_eq!(named_in(&env(&[]), true), None);
}

#[test]
fn a_jump_host_is_resolved_for_the_user_and_port_it_is_given() {
    let text = "Host web\n ProxyJump ops@edge:2222\nHost edge\n User gate\n\
                Match host edge user ops\n IdentityFile /ops-key\n";
    let config = Config::parse_text(text, "config");
    let of = |r: &Request| resolve(&config, r, &cx(), Mode::OpenSsh);
    let web = of(&Request::host("web"));
    let jumps = system::jumps(&web, of);
    assert_eq!((jumps[0].user(), jumps[0].port()), (Some("ops"), 2222));
    let plan = system::plan(&web, &jumps, &system_ready(), Authorisation::default(), None).unwrap();
    assert!(plan.config.contains("/ops-key") && !plan.config.contains("gate"), "{}", plan.config);
}
