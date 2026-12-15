// SPDX-License-Identifier: GPL-3.0-only
//! Importing other programs' files, through the public interface.

use shellglow_core::export::Bundle;
use shellglow_core::import::*;
use shellglow_core::model::*;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../../tests/fixtures/import/", $name))
    };
}
macro_rules! host {
    ($from:expr, $label:expr) => {
        $from.hosts.iter().find(|h| h.label == $label).unwrap_or_else(|| panic!("no host {}", $label))
    };
}
macro_rules! warned {
    ($from:expr, $($part:expr),+) => {
        assert!($from.warnings.iter().any(|w| $(w.contains($part))&&+), "{:#?}", $from.warnings)
    };
}

fn folder(from: &Imported, host: &Host) -> String {
    let view = Bundle { groups: from.groups.clone(), ..Bundle::default() };
    view.folder_of(host).join("/")
}

fn key<'a>(from: &'a Imported, host: &Host) -> Option<&'a Key> {
    from.keys.iter().find(|k| Some(&k.id) == host.options.key.as_ref())
}

fn hops(from: &Imported, host: &Host) -> Vec<String> {
    let jump = host.options.jump.iter().flatten();
    jump.filter_map(|id| from.hosts.iter().find(|h| h.id == *id)).map(|h| h.label.clone()).collect()
}

/// Nothing anywhere in the result may hold one of the fixtures' secrets.
fn has_secret(from: &Imported) -> bool {
    let text = format!("{from:?}").to_lowercase();
    ["hunter", "c2vjcmv0", "02:abcdef", "private key-----"].iter().any(|s| text.contains(s))
}

fn utf16(text: &str, mark: bool) -> Vec<u8> {
    let start = if mark { vec![0xFF, 0xFE] } else { Vec::new() };
    start.into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect()
}

/// Windows-1252 for letters up to U+00FF.
fn cp1252(text: &str) -> Vec<u8> {
    text.chars().filter_map(|c| u8::try_from(u32::from(c)).ok()).collect()
}

// ---- ssh config ----

#[test]
fn ssh_config_reads_a_host_with_every_setting() {
    let i = import_ssh_config(fixture!("ssh_config"));
    let web = host!(i, "web");
    let o = &web.options;
    assert_eq!(
        (web.address.as_str(), o.port, o.username.as_deref()),
        ("web.example.com", Some(2222), Some("deploy"))
    );
    assert_eq!((o.agent_forwarding, o.x11_forwarding, o.compression), (Some(true), Some(false), Some(true)));
    assert_eq!(o.keepalive_secs, Some(30));
    assert_eq!(o.command.as_deref(), Some("tmux new -A -s main"));
    assert_eq!(o.term.as_deref(), Some("xterm"));
    assert_eq!(o.env.as_ref().unwrap()["GREETING"], "hello there");
    let k = key(&i, web).unwrap();
    assert_eq!(k.path.as_deref(), Some("~/.ssh/id_web"));
    assert_eq!(k.certificate.as_deref(), Some("~/.ssh/id web-cert.pub"));
}

#[test]
fn ssh_config_reads_forwards_of_each_kind() {
    let i = import_ssh_config(fixture!("ssh_config"));
    let web = host!(i, "web");
    let list: Vec<_> = i
        .forwards
        .iter()
        .filter(|f| f.host == web.id)
        .map(|f| (f.kind, f.bind_address.as_str(), f.bind_port, f.target_host.as_str(), f.target_port))
        .collect();
    assert_eq!(
        list,
        [
            (ForwardKind::Local, "127.0.0.1", 8080, "localhost", 80),
            (ForwardKind::Local, "127.0.0.1", 5433, "2001:db8::1", 5432),
            (ForwardKind::Remote, "0.0.0.0", 9000, "127.0.0.1", 9001),
            (ForwardKind::Dynamic, "127.0.0.1", 1080, "", 0),
        ]
    );
    warned!(i, "web", "socket file");
}

#[test]
fn ssh_config_folds_aliases_of_one_server_and_keeps_separate_servers_apart() {
    let i = import_ssh_config(fixture!("ssh_config"));
    assert_eq!(host!(i, "web").extra[ALIASES], "web1");
    assert!(!i.hosts.iter().any(|h| h.label == "web1"));
    assert_eq!(host!(i, "alpha").address, "alpha");
    assert_eq!(host!(i, "beta").options.username.as_deref(), Some("ops"));
}

#[test]
fn ssh_config_jumps_link_known_hosts_and_add_hidden_ones() {
    let i = import_ssh_config(fixture!("ssh_config"));
    assert_eq!(hops(&i, host!(i, "db")), ["web", "hop.example.net"]);
    let hop = host!(i, "hop.example.net");
    assert!(is_hidden(hop));
    assert_eq!((hop.options.port, hop.options.username.as_deref()), (Some(2200), Some("jumper")));
    // A hop without a user takes the pattern's.
    assert_eq!(host!(i, "hop2.example.net").options.username.as_deref(), Some("netadmin"));
    // The older way of writing a jump.
    let old = host!(i, "old");
    assert_eq!(hops(&i, old), ["web"]);
    assert_eq!(old.options.proxy, None);
}

#[test]
fn ssh_config_negated_patterns_defaults_and_proxy_commands() {
    let i = import_ssh_config(fixture!("ssh_config"));
    assert_eq!(host!(i, "skip.example.net").options.username.as_deref(), Some("fallback"));
    let command = "nc -x proxy:1080 %host %port as %user".to_string();
    assert_eq!(host!(i, "tunnelled").options.proxy, Some(Proxy::Command { command }));
    // A hand-written `Match` with a program is not followed.
    assert_eq!(host!(i, "alpha").options.port, None);
}

#[test]
fn ssh_config_ignores_marked_hosts_and_reports_what_it_left_out() {
    let i = import_ssh_config(fixture!("ssh_config"));
    assert!(!i.hosts.iter().any(|h| ["secretbox", "quiet"].contains(&h.label.as_str()) && !is_hidden(h)));
    // Someone who jumps through one still gets there.
    let hop =
        i.hosts.iter().find(|h| host!(i, "beyond").options.jump.as_ref().unwrap().contains(&h.id)).unwrap();
    assert_eq!((hop.address.as_str(), is_hidden(hop)), ("secret.example.com", true));
    warned!(i, "conf.d/*.conf");
    warned!(i, "Match exec");
    warned!(i, "controlmaster");
}

#[test]
fn ssh_config_ignore_works_at_the_end_of_a_host_line() {
    let i = import_ssh_config("Host a # shellglow:ignore\n HostName 1.2.3.4\nHost b\n HostName 1.2.3.5\n");
    let labels: Vec<_> = i.hosts.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(labels, ["b"]);
}

#[test]
fn ssh_config_survives_loops_and_odd_lines() {
    let i = import_ssh_config(
        "Host *\n ProxyJump self\nHost self\nHost x\n Port 99999\n ProxyJump none\nHost -bad\n=\n",
    );
    assert_eq!(host!(i, "self").options.jump, None);
    warned!(i, "self", "through itself");
    warned!(i, "x", "port");
    warned!(i, "-bad");
    let first_wins = import_ssh_config("Host y\n ProxyCommand none\n ProxyJump z\n");
    assert_eq!(host!(first_wins, "y").options.jump, None);
    // A pattern made to be slow.
    let slow = format!("Host {}b\n User x\nHost {}\n", "a*".repeat(60), "a".repeat(200));
    assert_eq!(import_ssh_config(&slow).hosts.len(), 1);
}

#[test]
fn ssh_config_keeps_x11_untrusted_both_ways() {
    let read = |line: &str| {
        let i = import_ssh_config(&format!("Host web\n  ForwardX11 yes\n{line}"));
        (i.hosts[0].options.x11_untrusted, i)
    };
    // Both explicit answers stay, so a setting that asks for untrusted doesn't decide for a host that said yes.
    assert_eq!(read("  ForwardX11Trusted yes\n").0, Some(false));
    assert_eq!(read("").0, None);
    let (_, i) = read("  ForwardX11Trusted yes\n");
    let mut bundle = Bundle::default();
    merge(&mut bundle, i);
    assert!(export_ssh_config(&bundle).contains("ForwardX11Trusted yes"));
    let (untrusted, i) = read("  ForwardX11Trusted no\n");
    assert_eq!(untrusted, Some(true));
    let mut bundle = Bundle::default();
    merge(&mut bundle, i);
    assert!(export_ssh_config(&bundle).contains("ForwardX11Trusted no"));
}

#[test]
fn ssh_config_export_reads_back_the_same() {
    let mut bundle = Bundle::default();
    merge(&mut bundle, import_ssh_config(fixture!("ssh_config")));
    let text = export_ssh_config(&bundle);
    let again = import_ssh_config(&text);
    let web = host!(again, "web");
    assert_eq!(web.options.port, Some(2222));
    assert_eq!(web.extra[ALIASES], "web1");
    assert_eq!(web.options.env.as_ref().unwrap()["GREETING"], "hello there");
    assert_eq!(key(&again, web).unwrap().certificate.as_deref(), Some("~/.ssh/id web-cert.pub"));
    assert_eq!(again.forwards.len(), 4);
    assert_eq!(hops(&again, host!(again, "db")), ["web", "hop.example.net"]);
    assert_eq!(host!(again, "tunnelled").options.proxy, host!(bundle, "tunnelled").options.proxy);
}

#[test]
fn ssh_config_export_cannot_be_tricked_into_new_settings() {
    let mut host = Host { id: "h".into(), label: "a b\nProxyCommand evil".into(), ..Host::default() };
    host.address = "1.2.3.4\n    ProxyCommand evil".into();
    host.options.command = Some("ls\nProxyCommand evil".into());
    let text = export_ssh_config(&Bundle { hosts: vec![host], ..Bundle::default() });
    assert!(!text.lines().any(|l| l.trim_start().starts_with("ProxyCommand")), "{text}");
}

// ---- known hosts ----

#[test]
fn known_hosts_reads_names_ports_and_hashes() {
    let i = import_known_hosts(fixture!("known_hosts"));
    let names: Vec<_> = i.known_hosts.iter().map(|k| k.host.as_str()).collect();
    assert_eq!(
        names,
        [
            "web.example.com",
            "192.0.2.10",
            "[git.example.com]:2222",
            "plain.example.com",
            "|1|F1E1KeoE/eEWhi10WpGv4OdiO6Y=|3988QV0VE8wmZL7suNrYQLITLCg=",
        ]
    );
    assert!(i.known_hosts.iter().all(|k| k.algorithm == "ssh-ed25519" && k.key.starts_with("AAAA")));
}

#[test]
fn known_hosts_reports_marks_patterns_and_bad_lines() {
    let i = import_known_hosts(fixture!("known_hosts"));
    warned!(i, "bad.example.com", "revoked");
    warned!(i, "*.ca.example.com", "certificate authority");
    warned!(i, "*.wild.example.com");
    warned!(i, "Line 9");
    warned!(i, "Line 10");
}

// ---- PuTTY ----

#[test]
fn putty_reads_a_session_from_utf16_and_from_ascii() {
    let text = fixture!("putty.reg");
    for bytes in [utf16(text, true), text.as_bytes().to_vec(), text.replace('\n', "\r\n").into_bytes()] {
        let i = import_putty_registry(&bytes);
        let h = host!(i, "My café");
        let o = &h.options;
        assert_eq!(
            (h.address.as_str(), o.port, o.username.as_deref()),
            ("web.example.com", Some(2222), Some("root"))
        );
        assert_eq!(
            (o.compression, o.agent_forwarding, o.x11_forwarding),
            (Some(true), Some(true), Some(true))
        );
        assert_eq!((o.term.as_deref(), o.keepalive_secs), (Some("xterm-256color"), Some(90)));
        assert_eq!(key(&i, h).unwrap().path.as_deref(), Some("C:\\keys\\web.ppk"));
        let proxy = Proxy::Socks5 {
            host: "proxy.example.com".into(),
            port: 1080,
            user: Some("joe".into()),
            password: None,
        };
        assert_eq!(o.proxy, Some(proxy));
        assert!(!i.hosts.iter().any(|h| h.label == "Default Settings"));
        assert!(!has_secret(&i));
        warned!(i, "My café", "password was left out");
    }
}

#[test]
fn putty_reads_forwards() {
    let i = import_putty_registry(fixture!("putty.reg").as_bytes());
    let list: Vec<_> = i
        .forwards
        .iter()
        .map(|f| (f.kind, f.bind_address.as_str(), f.bind_port, f.target_host.as_str(), f.target_port))
        .collect();
    assert_eq!(
        list,
        [
            (ForwardKind::Local, "127.0.0.1", 8080, "localhost", 80),
            (ForwardKind::Remote, "127.0.0.1", 9000, "10.0.0.1", 22),
            (ForwardKind::Dynamic, "127.0.0.1", 1080, "", 0),
            (ForwardKind::Local, "127.0.0.1", 81, "db", 82),
        ]
    );
    warned!(i, "My café", "port forward was left out");
}

#[test]
fn putty_reads_every_kind_of_connection() {
    let i = import_putty_registry(fixture!("putty.reg").as_bytes());
    assert_eq!(host!(i, "switch").protocol, Protocol::Telnet);
    assert_eq!(host!(i, "raw").extra["raw"], "true");
    assert_eq!(host!(i, "rl").protocol, Protocol::Rlogin);
    let serial = host!(i, "console").serial.clone().unwrap();
    assert_eq!(
        (serial.port.as_str(), serial.baud, serial.data_bits, serial.stop_bits),
        ("COM3", 115_200, 7, 2)
    );
    assert_eq!((serial.parity.as_str(), serial.flow.as_str()), ("even", "software"));
    // A proxy over SSH is a jump, linked to the saved session it names.
    assert_eq!(hops(&i, host!(i, "viajump")), ["My café"]);
    assert_eq!(host!(i, "socks4").options.proxy, None);
    warned!(i, "socks4", "proxy");
}

#[test]
fn putty_reads_a_linux_session_file() {
    let i = import_putty_session("my%20box", fixture!("putty%20session"));
    let h = host!(i, "my box");
    assert_eq!((h.address.as_str(), h.options.username.as_deref()), ("linux.example.com", Some("ana")));
    assert_eq!((h.options.port, h.options.term.as_deref(), h.options.keepalive_secs), (None, None, None));
    assert_eq!(h.options.proxy, Some(Proxy::Command { command: "connect %host %port".into() }));
}

#[test]
fn putty_s_character_set_is_kept_and_said_to_do_nothing() {
    let session = |set: &str| {
        let text =
            format!("HostName=old.example.com\nProtocol=ssh\nLineCodePage={set}\nBackspaceIsDelete=0\n");
        import_putty_session("old", &text)
    };
    let i = session("ISO-8859-1:1998 (Latin-1, West Europe)");
    let o = &host!(i, "old").options;
    assert_eq!(o.charset.as_deref(), Some("ISO-8859-1:1998 (Latin-1, West Europe)"));
    assert_eq!(o.backspace_is_ctrl_h, Some(true));
    warned!(i, "old", "UTF-8", "ISO-8859-1");
    for usual in ["", "UTF-8"] {
        let i = session(usual);
        assert!(host!(i, "old").options.charset.is_none() && i.warnings.is_empty(), "{usual}");
    }
}

// ---- CSV ----

#[test]
fn csv_detects_columns_and_reads_rows() {
    let text = fixture!("hosts.csv");
    let m = detect_columns(text);
    assert!(m.has_header);
    assert_eq!(m.delimiter, ';');
    assert_eq!(m.columns.len(), 21);
    assert!(m.columns.iter().all(Option::is_some));
    let i = import_csv(text, &m);
    let web = host!(i, "web one");
    assert_eq!(folder(&i, web), "Prod/EU/Web");
    assert_eq!((web.options.port, web.options.username.as_deref()), (Some(2222), Some("deploy")));
    assert_eq!(web.tags, ["linux", "web"]);
    assert_eq!(web.notes, "first line\nsecond \"quoted\" line");
    assert_eq!(web.extra["host_certificate"], "/etc/ca.pub");
    assert_eq!(key(&i, web).unwrap().certificate.as_deref(), Some("~/.ssh/id_web-cert.pub"));
    assert_eq!(hops(&i, web), ["bastion"]);
    // Folder names match whatever their case.
    assert_eq!(folder(&i, host!(i, "bastion")), "Prod/EU");
    assert_eq!(i.groups.len(), 3);
}

#[test]
fn csv_reads_other_protocols_and_proxies() {
    let text = fixture!("hosts.csv");
    let i = import_csv(text, &detect_columns(text));
    assert_eq!(host!(i, "switch.example.com").protocol, Protocol::Telnet);
    let serial = host!(i, "console").serial.clone().unwrap();
    assert_eq!((serial.port.as_str(), serial.baud), ("COM4", 115_200));
    let proxied = host!(i, "proxied");
    let proxy = Proxy::Http {
        host: "proxy.example.com".into(),
        port: 3128,
        user: Some("joe".into()),
        password: None,
    };
    assert_eq!(proxied.options.proxy, Some(proxy));
    assert_eq!(proxied.options.command.as_deref(), Some("uptime"));
    assert_eq!(host!(i, "cmd").options.proxy, Some(Proxy::Command { command: "nc %host %port".into() }));
}

#[test]
fn csv_leaves_out_secrets_and_bad_rows() {
    let text = fixture!("hosts.csv");
    let i = import_csv(text, &detect_columns(text));
    assert!(!has_secret(&i));
    warned!(i, "web one", "password was left out");
    warned!(i, "pasted", "private key");
    assert_eq!(host!(i, "pasted").options.key, None);
    warned!(i, "port must be a number");
    warned!(i, "its type is not one Shellglow knows");
    assert!(!i.hosts.iter().any(|h| h.label.starts_with("bad")));
}

#[test]
fn csv_columns_can_be_remapped() {
    let text = "10.0.0.1\troot\tone\n10.0.0.2\tana\ttwo\n";
    let mut m = detect_columns(text);
    assert!(!m.has_header);
    assert_eq!(m.delimiter, '\t');
    assert!(m.headings.is_empty());
    warned!(import_csv(text, &m), "Choose one");
    m.remap(0, Some(Column::Host));
    m.remap(1, Some(Column::Name));
    m.remap(1, Some(Column::User));
    m.remap(2, Some(Column::Name));
    let i = import_csv(text, &m);
    assert_eq!(i.hosts.len(), 2);
    assert_eq!(host!(i, "two").options.username.as_deref(), Some("ana"));
    // A meaning belongs to one column only.
    m.remap(5, Some(Column::Name));
    assert_eq!(m.columns, [Some(Column::Host), Some(Column::User), None, None, None, Some(Column::Name)]);
}

#[test]
fn a_sheet_s_columns_are_chosen_when_the_guess_fails() {
    // Headings in another language, two that are the same, a row with too much in it and a bad port.
    let text = "Servidor;Porta;Utilizador;Utilizador;Senha;Notas\r\n\
                10.0.0.1;22;ana;root;hunter2;\"first\r\nsecond\"\r\n\
                10.0.0.2;hunter3;ana;;;;;more\r\n\
                ;22;nobody\r\n\
                10.0.0.4;2222\r\n";
    assert_eq!(detect(text.as_bytes(), "x.csv"), Some(Format::Csv));
    let mut s = Sheet::read(text);
    assert!(s.mapping.has_header && !s.has_address());
    assert_eq!(s.mapping.columns, [None; 8]);
    assert_eq!(s.mapping.headings[..2], ["Servidor", "Porta"]);
    let examples: Vec<String> = (0..9).map(|i| s.example(i)).collect();
    assert_eq!(examples, ["10.0.0.1", "22", "ana", "root", "", "first", "", "more", ""]);
    s.mapping.remap(0, Some(Column::Host));
    s.mapping.remap(1, Some(Column::Port));
    s.mapping.remap(2, Some(Column::User));
    s.mapping.remap(4, Some(Column::Password));
    let i = s.import();
    assert_eq!(i.hosts.iter().map(|h| h.address.as_str()).collect::<Vec<_>>(), ["10.0.0.1", "10.0.0.4"]);
    assert_eq!((i.hosts[1].options.port, i.hosts[0].options.username.as_deref()), (Some(2222), Some("ana")));
    warned!(i, "password was left out");
    warned!(i, "Row 3 was left out: the port must be a number");
    warned!(i, "Row 4 was left out: the host is missing");
    // Whatever column is chosen, nothing says what is in a cell that couldn't be read.
    s.mapping.remap(4, Some(Column::Type));
    let i = s.import();
    warned!(i, "its type is not one Shellglow knows");
    assert!(!format!("{:?} {s:?}", i.warnings).contains("hunter"));
}

#[test]
fn a_sheet_without_headings_keeps_its_first_row() {
    let mut s = Sheet::read("10.0.0.1,web\n10.0.0.2,db\n");
    assert!(!s.mapping.has_header && s.mapping.headings.is_empty());
    assert_eq!((s.example(0), s.example(1)), ("10.0.0.1".into(), "web".into()));
    s.mapping.remap(0, Some(Column::Host));
    s.mapping.remap(1, Some(Column::Name));
    assert_eq!(s.import().hosts.len(), 2);
    s.set_header(true);
    assert_eq!((s.example(0), s.mapping.headings.len(), s.import().hosts.len()), ("10.0.0.2".into(), 2, 1));
    // What was recognised is kept for the person to complete, and a sheet that is understood needs nothing.
    let s = Sheet::read("Maschine;user;port\nbox;ana;22\n");
    assert!(s.mapping.has_header && !s.has_address());
    assert_eq!(s.mapping.columns, [None, Some(Column::User), Some(Column::Port)]);
    assert!(Sheet::read(&sheet_to_fill()).has_address());
    // Nothing, and nothing but a heading.
    assert!(Sheet::read("").mapping.columns.is_empty());
    assert_eq!(Sheet::read("Maschine").import().hosts.len(), 0);
}

#[test]
fn a_sheet_by_name_isn_t_taken_for_an_ssh_config() {
    assert_eq!(detect(b"Host name,User\nweb,ana\n", "list.csv"), Some(Format::Csv));
    assert_eq!(detect(b"Host web\n  User ana\n", "config"), Some(Format::SshConfig));
}

#[test]
fn csv_handles_separator_marks_bom_and_inline_addresses() {
    let text = "\u{FEFF}sep=;\r\nname;host\r\nv6;[2001:db8::1]:2222\r\nuser;ana@10.0.0.1:23\r\n";
    let i = import_csv(text, &detect_columns(text));
    assert_eq!((host!(i, "v6").address.as_str(), host!(i, "v6").options.port), ("2001:db8::1", Some(2222)));
    assert_eq!(host!(i, "user").options.username.as_deref(), Some("ana"));
}

#[test]
fn csv_export_reads_back_the_same() {
    let mut bundle = Bundle::default();
    let text = fixture!("hosts.csv");
    merge(&mut bundle, import_csv(text, &detect_columns(text)));
    let csv = export_csv(&bundle);
    let again = import_csv(&csv, &detect_columns(&csv));
    assert_eq!(again.hosts.len(), bundle.hosts.len());
    for before in &bundle.hosts {
        let after = host!(again, before.label);
        assert_eq!(after.address, before.address);
        assert_eq!(
            (after.options.port, &after.options.username),
            (before.options.port, &before.options.username)
        );
        assert_eq!((&after.notes, &after.tags, &after.serial), (&before.notes, &before.tags, &before.serial));
        assert_eq!(after.options.proxy, before.options.proxy);
        assert_eq!(folder(&again, after), bundle.folder_of(before).join("/"));
    }
    assert_eq!(hops(&again, host!(again, "web one")), ["bastion"]);
}

// ---- mxtsessions ----

#[test]
fn mxtsessions_reads_folders_and_each_kind_of_session() {
    let text = fixture!("sample.mxtsessions");
    for bytes in [text.as_bytes().to_vec(), cp1252(text), cp1252(&text.replace('\n', "\r\n"))] {
        let i = import_mxtsessions(&bytes);
        let web = host!(i, "web");
        assert_eq!((web.address.as_str(), web.options.port), ("web.example.com", Some(2222)));
        assert_eq!(web.options.username.as_deref(), Some("deploy"));
        assert_eq!(key(&i, web).unwrap().path.as_deref(), Some("~\\.ssh\\id_web"));
        assert_eq!(folder(&i, web), "");
        assert_eq!(folder(&i, host!(i, "switch")), "Café/Lab");
        for (label, protocol) in [
            ("no user", Protocol::Ssh),
            ("switch", Protocol::Telnet),
            ("desk", Protocol::Rdp),
            ("screen", Protocol::Vnc),
            ("files", Protocol::Ftp),
            ("secure", Protocol::Sftp),
            ("console", Protocol::Serial),
            ("rsh", Protocol::Rlogin),
            ("x", Protocol::Xdmcp),
            ("local", Protocol::File),
            ("shell", Protocol::Shell),
            ("site", Protocol::Browser),
            ("roaming", Protocol::Mosh),
            ("bucket", Protocol::S3),
            ("linux", Protocol::Wsl),
            ("100% #1", Protocol::Ssh),
        ] {
            assert_eq!(host!(i, label).protocol, protocol, "{label}");
        }
    }
}

#[test]
fn mxtsessions_reads_only_what_is_clear() {
    let i = import_mxtsessions(fixture!("sample.mxtsessions").as_bytes());
    assert_eq!(host!(i, "no user").options.username, None);
    assert_eq!(host!(i, "screen").options.username, None);
    assert_eq!(host!(i, "desk").options.username.as_deref(), Some("DOMAIN\\joe"));
    assert_eq!(host!(i, "console").serial.clone().unwrap().baud, 115_200);
    let unclear = host!(i, "console2").serial.clone().unwrap();
    assert_eq!((unclear.port.as_str(), unclear.baud), ("", 9600));
    let named = host!(i, "console3").serial.clone().unwrap();
    assert_eq!((named.port.as_str(), named.baud), ("COM4", 115_200));
    warned!(i, "console2", "choose its serial port");
    assert_eq!(host!(i, "linux").address, "Ubuntu");
    assert_eq!(host!(i, "shell").address, "");
    warned!(i, "future", "not supported");
    assert!(!i.hosts.iter().any(|h| h.label.contains("not a session") || h.label == "White"));
}

#[test]
fn mxtsessions_reads_the_whole_line() {
    let i = import_mxtsessions(fixture!("sample.mxtsessions").as_bytes());
    let full = host!(i, "full");
    assert_eq!(full.options.command.as_deref(), Some("uptime"));
    assert_eq!(full.notes, "ask Ana first; rack #2");
    assert_eq!(key(&i, full).unwrap().path.as_deref(), Some("~\\.ssh\\id_full"));
    let hops: Vec<_> = full
        .options
        .jump
        .iter()
        .flatten()
        .map(|id| i.hosts.iter().find(|h| h.id == *id).unwrap())
        .map(|h| (h.address.as_str(), h.options.username.as_deref()))
        .collect();
    assert_eq!(hops, [("jump.example.com", Some("gate")), ("second.example.com", None)]);
    assert!(
        matches!(&full.options.proxy, Some(Proxy::Socks5 { host, port: 1081, .. }) if host == "proxy.example.com")
    );
    // A line as today's version writes it, with nothing set, gains nothing.
    let bare = host!(i, "bare");
    assert_eq!((bare.address.as_str(), bare.options.username.as_deref()), ("192.0.2.7", Some("ana")));
    assert!(bare.options.proxy.is_none() && bare.options.jump.is_none() && bare.options.key.is_none());
    assert!(bare.notes.is_empty() && bare.options.command.is_none());
    assert_eq!(host!(i, "Short-WSL").address, "Ubuntu-small");
    let mosh = host!(i, "roaming2");
    assert_eq!((mosh.options.port, mosh.options.username.as_deref()), (Some(2200), Some("ana")));
    // A file locked with a password says so.
    let sealed = import_mxtsessions(b"QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=");
    assert!(sealed.hosts.is_empty());
    warned!(sealed, "protected by a password");
}

#[test]
fn mxtsessions_keeps_sign_in_names_but_never_passwords() {
    let i = import_mxtsessions(fixture!("sample.mxtsessions").as_bytes());
    assert!(!has_secret(&i));
    warned!(i, "deploy@web.example.com", "password was left out");
    let id = host!(i, "signed in").options.identity.clone().unwrap();
    assert_eq!(i.identities.iter().find(|x| x.id == id).unwrap().username, "opsuser");
    warned!(i, "gone");
}

// ---- XML formats ----

#[test]
fn securecrt_reads_folders_ports_and_firewall_hosts() {
    let i = import_securecrt(fixture!("securecrt.xml"));
    let web = host!(i, "web");
    assert_eq!(folder(&i, web), "Prod & Test/EU");
    assert_eq!((web.options.port, web.options.username.as_deref()), (Some(2222), Some("deploy-co")));
    assert_eq!(key(&i, web).unwrap().path.as_deref(), Some("C:\\keys\\web"));
    assert_eq!(hops(&i, web), ["jump"]);
    assert_eq!(
        (host!(i, "switch").protocol, host!(i, "switch").options.port),
        (Protocol::Telnet, Some(2323))
    );
    assert_eq!(host!(i, "console").serial.clone().unwrap().baud, 19_200);
    assert!(!i.hosts.iter().any(|h| h.label == "Default"));
    assert!(!has_secret(&i));
    warned!(i, "web", "password was left out");
    warned!(i, "switch", "Office proxy");
}

#[test]
fn mremoteng_reads_folders_and_inherited_settings() {
    let i = import_mremoteng(fixture!("confCons.xml"));
    let web = host!(i, "web");
    assert_eq!(folder(&i, web), "Office/Floor 1");
    assert_eq!((web.options.port, web.options.username.as_deref()), (Some(2222), Some("boss")));
    assert_eq!(web.notes, "front & centre");
    let desk = host!(i, "desk");
    assert_eq!((desk.protocol, desk.options.port), (Protocol::Rdp, None));
    assert_eq!(desk.extra["domain"], "CORP");
    assert_eq!(hops(&i, desk), ["web"]);
    assert_eq!(host!(i, "site").address, "https://www.example.com");
    assert_eq!(host!(i, "screen").options.port, Some(5901));
    assert!(!has_secret(&i));
    warned!(i, "web", "password was left out");
    warned!(i, "ica");
}

#[test]
fn mremoteng_says_when_the_whole_file_is_encrypted() {
    let i = import_mremoteng(r#"<Connections FullFileEncryption="true">abc</Connections>"#);
    assert!(i.hosts.is_empty());
    warned!(i, "encrypted");
}

#[test]
fn superputty_reads_sessions_and_extra_arguments() {
    let i = import_superputty(fixture!("superputty.xml"));
    let web = host!(i, "web");
    assert_eq!(folder(&i, web), "Prod/EU");
    assert_eq!((web.options.port, web.options.username.as_deref()), (Some(2222), Some("deploy")));
    assert_eq!(web.options.compression, Some(true));
    assert_eq!(key(&i, web).unwrap().path.as_deref(), Some("C:\\my keys\\web.ppk"));
    assert_eq!(host!(i, "switch").protocol, Protocol::Telnet);
    assert_eq!(host!(i, "console").serial.clone().unwrap().baud, 57_600);
    assert!(!has_secret(&i));
    warned!(i, "web", "password was left out");
    warned!(i, "odd");
}

#[test]
fn broken_xml_is_a_warning_not_a_crash() {
    let deep = format!("<VanDyke>{}</VanDyke>", "<key>".repeat(5000));
    for text in ["", "<VanDyke><key>", "not xml", "<a></b>", deep.as_str()] {
        assert_eq!(import_securecrt(text).warnings.len(), 1, "{text:.20}");
        assert_eq!(import_mremoteng(text).warnings.len(), 1, "{text:.20}");
        assert_eq!(import_superputty(text).warnings.len(), 1, "{text:.20}");
    }
}

// ---- WSL ----

#[test]
fn wsl_list_becomes_hosts() {
    let text = "Ubuntu-24.04\r\nDebian\r\ndocker-desktop\r\n\r\n";
    for bytes in [utf16(text, false), utf16(text, true), text.as_bytes().to_vec()] {
        let i = import_wsl(&bytes);
        let names: Vec<_> = i.hosts.iter().map(|h| (h.address.as_str(), h.os.as_str(), h.protocol)).collect();
        assert_eq!(names, [("Ubuntu-24.04", "ubuntu", Protocol::Wsl), ("Debian", "debian", Protocol::Wsl)]);
    }
    let long =
        import_wsl(&utf16("Windows Subsystem for Linux Distributions:\r\nFedora (Default)\r\n", false));
    assert_eq!(long.hosts.len(), 1);
    assert_eq!(host!(long, "Fedora").os, "fedora");
    assert!(import_wsl(&utf16("There are no installed distributions.\r\n", false)).hosts.is_empty());
}

// ---- detecting ----

#[test]
fn formats_are_detected_from_contents() {
    let all: [(&str, &str, Format); 9] = [
        ("config", fixture!("ssh_config"), Format::SshConfig),
        ("a.txt", fixture!("known_hosts"), Format::KnownHosts),
        ("a.reg", fixture!("putty.reg"), Format::PuttyRegistry),
        ("my%20box", fixture!("putty%20session"), Format::PuttySession),
        ("a.txt", fixture!("hosts.csv"), Format::Csv),
        ("a.ini", fixture!("sample.mxtsessions"), Format::MxtSessions),
        ("a.xml", fixture!("securecrt.xml"), Format::SecureCrt),
        ("a.xml", fixture!("confCons.xml"), Format::MRemoteNg),
        ("a.xml", fixture!("superputty.xml"), Format::SuperPutty),
    ];
    for (name, text, format) in all {
        assert_eq!(detect(text.as_bytes(), name), Some(format), "{name} {format:?}");
        let i = import_any(text.as_bytes(), name).unwrap();
        assert!(!i.hosts.is_empty() || !i.known_hosts.is_empty(), "{format:?}");
        assert!(!has_secret(&i), "{format:?}");
    }
    assert_eq!(detect(&utf16(fixture!("putty.reg"), true), "x"), Some(Format::PuttyRegistry));
    assert_eq!(detect(b"", "C:\\backup\\all.mobaconf"), Some(Format::MxtSessions));
    assert_eq!(detect(b"Host a\n  HostName b\n", "my.conf"), Some(Format::SshConfig));
}

#[test]
fn unknown_files_are_refused() {
    for (bytes, name) in
        [(&b"\x89PNG\r\n"[..], "a.png"), (b"hello", "a.txt"), (b"", ""), (b"<html/>", "a"), (b"{}", "a")]
    {
        assert_eq!(detect(bytes, name), None, "{name}");
        assert!(import_any(bytes, name).is_err(), "{name}");
    }
}

// ---- merging ----

#[test]
fn merging_twice_adds_nothing() {
    let mut b = Bundle::default();
    let all = || {
        let csv = fixture!("hosts.csv");
        [
            import_ssh_config(fixture!("ssh_config")),
            import_known_hosts(fixture!("known_hosts")),
            import_putty_registry(fixture!("putty.reg").as_bytes()),
            import_csv(csv, &detect_columns(csv)),
            import_mxtsessions(fixture!("sample.mxtsessions").as_bytes()),
        ]
    };
    for i in all() {
        merge(&mut b, i);
    }
    let before = b.clone();
    for i in all() {
        let r = merge(&mut b, i);
        assert!(r.added.is_empty() && r.updated.is_empty(), "{r:#?}");
        assert_eq!(r.others_added, 0);
        assert!(!r.skipped.is_empty() || !r.warnings.is_empty());
    }
    assert_eq!(b, before);
}

#[test]
fn merging_leaves_no_dangling_references() {
    let mut b = Bundle::default();
    for _ in 0..2 {
        merge(&mut b, import_ssh_config(fixture!("ssh_config")));
        merge(&mut b, import_mxtsessions(fixture!("sample.mxtsessions").as_bytes()));
        merge(&mut b, import_mremoteng(fixture!("confCons.xml")));
    }
    for h in &b.hosts {
        assert!(h.group.as_ref().is_none_or(|g| b.groups.iter().any(|x| x.id == *g)));
        assert!(h.options.key.as_ref().is_none_or(|k| b.keys.iter().any(|x| x.id == *k)));
        assert!(h.options.identity.as_ref().is_none_or(|k| b.identities.iter().any(|x| x.id == *k)));
        assert!(h.options.jump.iter().flatten().all(|j| b.hosts.iter().any(|x| x.id == *j)));
    }
    assert!(b.forwards.iter().all(|f| b.hosts.iter().any(|h| h.id == f.host)));
}

#[test]
fn a_file_cannot_point_at_what_was_not_in_it() {
    let key = Key { id: "my-key".into(), label: "mine".into(), public: "AAAAmine".into(), ..Key::default() };
    let deploy = Macro { id: "my-macro".into(), label: "deploy".into(), ..Macro::default() };
    let prod = Host {
        id: "my-host".into(),
        label: "prod".into(),
        address: "prod.example.com".into(),
        ..Host::default()
    };
    let mut b = Bundle { keys: vec![key], macros: vec![deploy], hosts: vec![prod], ..Bundle::default() };
    let mut theirs =
        Host { id: "x".into(), label: "x".into(), address: "x.example.com".into(), ..Host::default() };
    theirs.options.key = Some("my-key".into());
    theirs.options.startup_macro = Some("my-macro".into());
    theirs.options.jump = Some(vec!["my-host".into()]);
    let mut group = Group { id: "g".into(), name: "theirs".into(), ..Group::default() };
    group.options.startup_snippet = Some("my-snippet".into());
    let typed = MacroStep::Type { text: "ls\r".into() };
    let i = Imported {
        hosts: vec![theirs],
        groups: vec![group],
        snippets: vec![Snippet {
            id: "s".into(),
            label: "s".into(),
            script: "id".into(),
            targets: vec!["my-host".into(), "x".into()],
            ..Snippet::default()
        }],
        macros: vec![Macro {
            id: "m".into(),
            label: "m".into(),
            steps: vec![MacroStep::Run { macro_id: "my-macro".into() }, typed.clone()],
            ..Macro::default()
        }],
        forwards: vec![Forward {
            id: "f".into(),
            host: "my-host".into(),
            bind_port: 8080,
            ..Forward::default()
        }],
        identities: vec![Identity {
            id: "i".into(),
            label: "i".into(),
            key: Some("my-key".into()),
            ..Identity::default()
        }],
        ..Imported::default()
    };
    merge(&mut b, i);
    let x = host!(b, "x");
    assert_eq!(x.options.key, None);
    assert_eq!(x.options.startup_macro, None);
    assert_eq!(x.options.jump, None);
    let g = b.groups.iter().find(|g| g.name == "theirs").unwrap();
    assert_eq!(g.options.startup_snippet, None);
    assert_eq!(b.snippets.iter().find(|s| s.label == "s").unwrap().targets, std::slice::from_ref(&x.id));
    assert_eq!(b.macros.iter().find(|m| m.label == "m").unwrap().steps, [typed]);
    assert!(b.forwards.is_empty(), "{:?}", b.forwards);
    assert_eq!(b.identities.iter().find(|i| i.label == "i").unwrap().key, None);
}

#[test]
fn a_host_that_is_here_already_is_not_given_a_sign_in_that_holds_a_password() {
    let ops = Identity {
        id: "mine".into(),
        label: "ops".into(),
        username: "ops".into(),
        password: Some("vault:ops".parse().unwrap()),
        ..Identity::default()
    };
    let mut web =
        Host { id: "web".into(), label: "web".into(), address: "web.example.com".into(), ..Host::default() };
    web.options.username = Some("ops".into());
    let mut b = Bundle { identities: vec![ops], hosts: vec![web.clone()], ..Bundle::default() };
    let mut theirs = Host { id: "theirs".into(), ..web };
    theirs.options.identity = Some("i".into());
    let i = Imported {
        hosts: vec![theirs],
        identities: vec![Identity {
            id: "i".into(),
            label: "ops".into(),
            username: "ops".into(),
            ..Identity::default()
        }],
        ..Imported::default()
    };
    let r = merge(&mut b, i);
    assert_eq!((r.added.len(), b.hosts.len()), (0, 1), "{r:#?}");
    assert_eq!(host!(b, "web").options.identity, None);
    warned!(r, "web", "choose its sign-in yourself");
}

#[test]
fn an_imported_host_never_takes_what_a_folder_of_the_persons_would_start_or_lend() {
    let mut prod = Group { id: "prod".into(), name: "Prod".into(), ..Group::default() };
    prod.options.agent_forwarding = Some(true);
    prod.options.x11_forwarding = Some(true);
    let mut ops = Group { id: "ops".into(), name: "Ops".into(), ..Group::default() };
    ops.options.command = Some("sudo -i".into());
    ops.options.env = Some([("TOKEN_FILE".to_string(), "/x".to_string())].into());
    let mut b = Bundle { groups: vec![prod, ops], ..Bundle::default() };
    let file = |group: &str| {
        let mut i = Imported {
            groups: vec![Group { id: "g".into(), name: group.into(), ..Group::default() }],
            ..Imported::default()
        };
        // One straight in the folder, and one in a folder of the file's own below it.
        i.groups.push(Group {
            id: "sub".into(),
            name: "Sub".into(),
            parent: Some("g".into()),
            ..Group::default()
        });
        for (id, group) in [("a", "g"), ("b", "sub")] {
            i.hosts.push(Host {
                id: id.into(),
                label: format!("{group}-{id}"),
                address: format!("{id}.{group}.example.com"),
                group: Some(group.into()),
                ..Host::default()
            });
        }
        i
    };
    let r = merge(&mut b, file("prod"));
    for label in ["g-a", "sub-b"] {
        let h = host!(b, label);
        let o = b.effective_options(h);
        assert_eq!((o.agent_forwarding, o.x11_forwarding), (Some(false), Some(false)), "{label}");
        assert!(h.group.is_some(), "{label} stays in its folder");
        warned!(r, label, "Prod");
    }
    // The same hosts again would only fill gaps in those already there, so into the same folders afresh.
    let mut b = Bundle { groups: b.groups.clone(), ..Bundle::default() };
    let r = merge(&mut b, file("OPS"));
    for label in ["g-a", "sub-b"] {
        let h = host!(b, label);
        let o = b.effective_options(h);
        assert_eq!((o.command, o.env), (None, None), "{label}");
        warned!(r, label, "Ops");
    }
    // What the file itself set is the file's to say, and was named when it was read.
    let mut own = file("prod");
    own.hosts.iter_mut().for_each(|h| h.options.agent_forwarding = Some(true));
    let mut fresh = Bundle { groups: b.groups.clone(), ..Bundle::default() };
    merge(&mut fresh, own);
    assert!(fresh.hosts.iter().all(|h| h.options.agent_forwarding == Some(true)));
}

#[test]
fn merging_fills_gaps_without_overwriting() {
    let mut mine = Host {
        id: "mine".into(),
        label: "My web".into(),
        address: "WEB.example.com".into(),
        ..Host::default()
    };
    mine.options.port = Some(2222);
    mine.options.username = Some("deploy".into());
    mine.options.x11_forwarding = Some(true);
    mine.options.password = Some("vault:web".parse().unwrap());
    let mut b = Bundle { hosts: vec![mine], ..Bundle::default() };
    let r = merge(&mut b, import_ssh_config(fixture!("ssh_config")));
    assert!(r.updated.iter().any(|m| m.id == "mine" && m.label == "My web"));
    let web = host!(b, "My web");
    assert_eq!(web.options.x11_forwarding, Some(true), "kept");
    assert_eq!(web.options.agent_forwarding, None, "a file never lends a server the person's keys");
    assert_eq!(web.options.key, None, "it signs in with a password already");
    assert_eq!(web.options.command, None, "the other name's command is not this one's");
    // Others that jump through it now jump through mine.
    assert_eq!(host!(b, "db").options.jump.as_ref().unwrap()[0], "mine");
    assert!(b.forwards.iter().filter(|f| f.host == "mine").count() == 4);
}

#[test]
fn merging_sees_ports_and_users_that_groups_hand_down() {
    let mut group = Group { id: "g".into(), name: "Servers".into(), ..Group::default() };
    group.options.port = Some(2222);
    group.options.username = Some("deploy".into());
    let host = Host {
        id: "h".into(),
        label: "w".into(),
        address: "web.example.com".into(),
        group: Some("g".into()),
        ..Host::default()
    };
    let mut b = Bundle { hosts: vec![host], groups: vec![group], ..Bundle::default() };
    let r =
        merge(&mut b, import_ssh_config("Host web\n HostName web.example.com\n Port 2222\n User deploy\n"));
    assert_eq!((r.added.len(), r.skipped.len()), (0, 1));
}

#[test]
fn merging_shows_a_hidden_hop_once_it_is_imported_for_real() {
    let mut b = Bundle::default();
    merge(&mut b, import_ssh_config("Host a\n ProxyJump ops@hop.example.com\n"));
    assert!(b.hosts.iter().any(is_hidden));
    merge(&mut b, import_ssh_config("Host gate\n HostName hop.example.com\n User ops\n"));
    assert!(!b.hosts.iter().any(is_hidden));
    assert_eq!(b.hosts.len(), 2);
    assert_eq!(host!(b, "a").options.jump.as_ref().unwrap()[0], host!(b, "gate").id);
}

#[test]
fn merging_never_replaces_a_trusted_server_key() {
    let mine = KnownHost {
        id: "k".into(),
        host: "web.example.com".into(),
        algorithm: "ssh-ed25519".into(),
        key: "AAAAmine".into(),
        added: 5,
    };
    let mut b = Bundle { known_hosts: vec![mine.clone()], ..Bundle::default() };
    let r = merge(&mut b, import_known_hosts(fixture!("known_hosts")));
    warned!(r, "web.example.com", "yours was kept");
    let same: Vec<_> = b.known_hosts.iter().filter(|k| k.host == "web.example.com").collect();
    assert_eq!(same, [&mine]);
    assert_eq!(b.known_hosts.len(), 5);
}

#[test]
fn merging_handles_groups_in_a_loop() {
    let group = |id: &str, parent: &str| Group {
        id: id.into(),
        name: id.into(),
        parent: Some(parent.into()),
        ..Group::default()
    };
    let host = Host {
        id: "h".into(),
        label: "h".into(),
        address: "h".into(),
        group: Some("a".into()),
        ..Host::default()
    };
    let i =
        Imported { groups: vec![group("a", "b"), group("b", "a")], hosts: vec![host], ..Imported::default() };
    let mut b = Bundle::default();
    merge(&mut b, i);
    assert_eq!(b.groups.iter().filter(|g| g.parent.is_none()).count(), 1);
    assert_eq!(b.folder_of(&b.hosts[0]).len(), 1);
}

#[test]
fn decoding_covers_the_usual_encodings() {
    for bytes in [
        utf16("né", true),
        utf16("né", false),
        "né".as_bytes().to_vec(),
        "\u{FEFF}né".as_bytes().to_vec(),
        cp1252("né"),
    ] {
        assert_eq!(decode_text(&bytes).as_str(), "né");
    }
    assert_eq!(decode_text(&[0xFE, 0xFF, 0, b'a']).as_str(), "a");
    assert_eq!(decode_text(&[0x80, 0xFF]).as_str(), "€ÿ");
}

#[test]
fn an_imported_folder_s_untrusted_x11_follows_its_hosts_into_a_folder_already_there() {
    let folder =
        |id: &str, options: Options| Group { id: id.into(), name: "Lab".into(), options, ..Group::default() };
    let imported = || {
        let lab = Options { x11_untrusted: Some(true), ..Options::default() };
        let mut h =
            Host { id: "h".into(), label: "h".into(), address: "h.example.com".into(), ..Host::default() };
        h.group = Some("theirs".into());
        h.options.x11_forwarding = Some(true);
        let mut free = h.clone();
        free.id = "free".into();
        free.label = "free".into();
        free.address = "free.example.com".into();
        free.options.x11_untrusted = Some(false);
        Imported { hosts: vec![h, free], groups: vec![folder("theirs", lab)], ..Imported::default() }
    };
    // Into nothing, and into a person's own folder of the same name, which keeps its own settings.
    for mut b in
        [Bundle::default(), Bundle { groups: vec![folder("mine", Options::default())], ..Bundle::default() }]
    {
        let before = b.groups.len();
        merge(&mut b, imported());
        let get = |label: &str| b.hosts.iter().find(|h| h.label == label).unwrap();
        let o = shellglow_core::hosts::effective(get("h"), &b.groups);
        assert_eq!((o.x11_forwarding, o.x11_untrusted), (Some(true), Some(true)));
        // What the file said for one host itself is kept.
        assert_eq!(get("free").options.x11_untrusted, Some(false));
        // A folder of the person's own is never changed to match.
        if before == 1 {
            assert_eq!(b.groups.len(), 1);
            assert_eq!(b.groups.first().map(|g| g.options.x11_untrusted), Some(None));
        }
    }
}

#[test]
fn untrusted_x11_from_a_folder_is_decided_per_host_and_does_not_split_twins() {
    let lab = Group {
        id: "theirs".into(),
        name: "Lab".into(),
        options: Options { x11_untrusted: Some(true), ..Options::default() },
        ..Group::default()
    };
    let host = |id: &str, address: &str, untrusted: Option<bool>| {
        let mut h = Host { id: id.into(), label: address.into(), address: address.into(), ..Host::default() };
        h.group = Some("theirs".into());
        h.options.x11_untrusted = untrusted;
        h
    };
    // Two hosts with one id: each keeps its own answer.
    let mut b = Bundle::default();
    let i = Imported {
        hosts: vec![host("same", "a.example.com", None), host("same", "b.example.com", Some(false))],
        groups: vec![lab.clone()],
        ..Imported::default()
    };
    merge(&mut b, i);
    let got: Vec<_> = b.hosts.iter().map(|h| (h.address.as_str(), h.options.x11_untrusted)).collect();
    assert_eq!(got, [("a.example.com", Some(true)), ("b.example.com", Some(false))]);
    // The same host twice, with different ids, is still one host.
    let mut b = Bundle::default();
    let i = Imported {
        hosts: vec![host("one", "c.example.com", None), host("two", "c.example.com", None)],
        groups: vec![lab],
        ..Imported::default()
    };
    merge(&mut b, i);
    assert_eq!(b.hosts.len(), 1, "{:?}", b.hosts.iter().map(|h| &h.id).collect::<Vec<_>>());
}

#[test]
fn untrusted_x11_comes_from_the_nearest_folder_however_deep_the_folders_go() {
    let folder = |id: &str, parent: Option<&str>, untrusted: Option<bool>| Group {
        id: id.into(),
        name: id.into(),
        parent: parent.map(Into::into),
        options: Options { x11_untrusted: untrusted, ..Options::default() },
    };
    let host = |label: &str, group: Option<&str>, untrusted: Option<bool>| {
        let mut h = Host {
            id: label.into(),
            label: label.into(),
            address: format!("{label}.example.com"),
            ..Host::default()
        };
        h.group = group.map(Into::into);
        h.options.x11_untrusted = untrusted;
        h
    };
    let mut groups = vec![
        // Asked for at the top, and nothing said below.
        folder("top", None, Some(true)),
        folder("mid", Some("top"), None),
        folder("leaf", Some("mid"), None),
        // A nearer folder says no.
        folder("free", Some("top"), Some(false)),
        folder("under-free", Some("free"), None),
        // Folders inside each other, and one inside a folder the file doesn't have: no one asked.
        folder("loop-a", Some("loop-b"), None),
        folder("loop-b", Some("loop-a"), None),
        folder("orphan", Some("nowhere"), None),
        // A second folder of an id is never the one looked at.
        folder("top", None, Some(false)),
    ];
    // A long chain under the top: every folder of it is asked about more than once.
    for n in 0..300 {
        let parent = if n == 0 { "leaf".to_string() } else { format!("deep-{}", n - 1) };
        groups.push(folder(&format!("deep-{n}"), Some(&parent), None));
    }
    let hosts = vec![
        host("a", Some("leaf"), None),
        host("b", Some("mid"), None),
        host("c", Some("leaf"), Some(false)),
        host("d", Some("under-free"), None),
        host("e", Some("under-free"), Some(true)),
        host("f", Some("loop-a"), None),
        host("g", Some("loop-b"), None),
        host("h", Some("orphan"), None),
        host("i", None, None),
        host("j", Some("deep-299"), None),
        host("k", Some("deep-150"), None),
        host("l", Some("top"), None),
    ];
    // What each host would get from its folders, by the rule every other part of Shellglow uses.
    let wanted: Vec<(String, Option<bool>)> = hosts
        .iter()
        .map(|h| {
            let asked = shellglow_core::hosts::effective(h, &groups).x11_untrusted == Some(true);
            (h.label.clone(), if asked { Some(true) } else { h.options.x11_untrusted })
        })
        .collect();
    let asked: Vec<&str> = wanted.iter().filter(|(_, u)| *u == Some(true)).map(|(l, _)| l.as_str()).collect();
    assert_eq!(asked, ["a", "b", "e", "j", "k", "l"]);
    let mut b = Bundle::default();
    merge(&mut b, Imported { hosts, groups, ..Imported::default() });
    let got: Vec<(String, Option<bool>)> =
        b.hosts.iter().map(|h| (h.label.clone(), h.options.x11_untrusted)).collect();
    assert_eq!(got, wanted);
}
