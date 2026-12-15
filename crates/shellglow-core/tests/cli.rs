// SPDX-License-Identifier: GPL-3.0-only
//! The command line, quick connect and links, through the public interface.

use shellglow_core::cli::*;
use shellglow_core::model::*;

fn parse(args: &[&str]) -> Result<Cli, String> {
    Cli::parse(args.iter().copied()).map_err(|e| e.to_string())
}

fn error(args: &[&str]) -> String {
    parse(args).err().unwrap_or_default()
}

/// Protocol, address, port and user of something typed.
fn typed(text: &str) -> (Protocol, String, Option<u16>, Option<String>) {
    match parse_quick_connect(text) {
        Ok(q) => (q.host.protocol, q.host.address, q.host.options.port, q.host.options.username),
        Err(e) => (Protocol::File, e.to_string(), None, None),
    }
}

fn place(
    protocol: Protocol,
    address: &str,
    port: impl Into<Option<u16>>,
    user: &str,
) -> (Protocol, String, Option<u16>, Option<String>) {
    (protocol, address.into(), port.into(), Some(user.to_string()).filter(|u| !u.is_empty()))
}

#[test]
fn no_arguments_open_the_window() {
    assert_eq!(parse(&[]).unwrap(), Cli::default());
}

#[test]
fn every_action_is_understood() {
    let all = [
        (vec!["backup.sh"], Action::RunScript("backup.sh".into())),
        (vec!["--exec", "uptime -p"], Action::Exec("uptime -p".into())),
        (vec!["--exec=-v"], Action::Exec("-v".into())),
        (vec!["--exec", "-v"], Action::Exec("-v".into())),
        (vec!["--new-tab", "top"], Action::NewTab("top".into())),
        (vec!["--open", "My web"], Action::OpenHost("My web".into())),
        (vec!["--run-macro=deploy"], Action::RunMacro("deploy".into())),
        (vec!["--open-folder", "C:\\a b"], Action::OpenFolder("C:\\a b".into())),
        (vec!["--edit", "a.txt"], Action::Edit("a.txt".into())),
        (vec!["--view", "a.png"], Action::View("a.png".into())),
        (
            vec!["--compare-files", "a", "b"],
            Action::CompareFiles(std::path::absolute("a").unwrap(), std::path::absolute("b").unwrap()),
        ),
        (
            vec!["--compare-folders", "a", "b"],
            Action::CompareFolders(std::path::absolute("a").unwrap(), std::path::absolute("b").unwrap()),
        ),
        (vec!["--import", "a.csv"], Action::Import("a.csv".into())),
        (vec!["web.shellglow"], Action::Import("web.shellglow".into())),
        (vec!["--export", "a.json"], Action::Export("a.json".into())),
        (vec!["--help"], Action::Help),
        (vec!["-h"], Action::Help),
        (vec!["--version"], Action::Version),
        (vec!["-V"], Action::Version),
        (vec!["--edit", "a", "--help"], Action::Help),
    ];
    for (args, action) in all {
        assert_eq!(parse(&args).unwrap().action, action, "{args:?}");
    }
}

#[test]
fn options_go_with_any_action_in_any_order() {
    let cli = parse(&[
        "--hidden",
        "script.sh",
        "--profile",
        "p",
        "--dpi",
        "144",
        "--screenshot",
        "s.PNG",
        "--startup-probe",
    ])
    .unwrap();
    assert_eq!(
        cli,
        Cli {
            action: Action::RunScript("script.sh".into()),
            hidden: true,
            profile: Some("p".into()),
            dpi: Some(144),
            screenshot: Some("s.PNG".into()),
            startup_probe: true,
        }
    );
}

#[test]
fn mistakes_get_clear_messages() {
    assert!(error(&["--opne", "x"]).contains("did you mean --open?"));
    assert!(error(&["--zzzzzzzzzz"]).contains("see --help"));
    assert!(error(&["--exec"]).contains("--exec needs a command"));
    assert!(error(&["--exec", "--hidden"]).contains("--exec needs a command"));
    assert!(error(&["--compare-files", "a"]).contains("needs two files"));
    assert!(error(&["--hidden=yes"]).contains("does not take a value"));
    assert!(error(&["--edit", "a", "--view", "b"]).contains("use --edit or --view, not both"));
    assert!(error(&["a.sh", "b.sh"]).contains("only once"));
    assert!(error(&["--screenshot", "a.jpg"]).contains(".png"));
    for dpi in ["95", "241", "x"] {
        assert!(error(&["--dpi", dpi]).contains("96 to 240"), "{dpi}");
    }
    assert_eq!(parse(&["--dpi", "96"]).unwrap().dpi, Some(96));
    assert_eq!(parse(&["--dpi", "240"]).unwrap().dpi, Some(240));
}

#[test]
fn help_names_every_option() {
    for option in [
        "--exec",
        "--new-tab",
        "--open",
        "--run-macro",
        "--open-folder",
        "--hidden",
        "--profile",
        "--edit",
        "--view",
        "--compare-files",
        "--compare-folders",
        "--dpi",
        "--screenshot",
        "--startup-probe",
        "--import",
        "--export",
        "--connect",
        "--help",
        "--version",
    ] {
        assert!(HELP.contains(option), "{option}");
    }
}

#[test]
fn connections_can_be_given_on_the_command_line() {
    for args in [
        vec!["ssh", "ana@web.example.com", "-p", "2222"],
        vec!["ssh://ana@web.example.com:2222"],
        vec!["--connect", "ssh://ana@web.example.com:2222"],
        vec!["--connect", "ssh ana@web.example.com -p 2222"],
        vec!["ana@web.example.com:2222"],
        vec!["--hidden", "ssh", "-p2222", "-l", "ana", "web.example.com"],
    ] {
        let Action::Connect(q) = parse(&args).unwrap().action else { panic!("{args:?}") };
        assert_eq!(
            (q.host.address.as_str(), q.host.options.port),
            ("web.example.com", Some(2222)),
            "{args:?}"
        );
        assert_eq!(q.host.options.username.as_deref(), Some("ana"), "{args:?}");
    }
}

#[test]
fn quick_connect_understands_addresses() {
    use Protocol::*;
    for (text, expected) in [
        ("web.example.com", place(Ssh, "web.example.com", None, "")),
        ("ana@web:2222", place(Ssh, "web", 2222, "ana")),
        ("ana@web 2222", place(Ssh, "web", 2222, "ana")),
        ("web:22", place(Ssh, "web", None, "")),
        ("a@corp@web", place(Ssh, "web", None, "a@corp")),
        ("CORP\\ana@web", place(Ssh, "web", None, "CORP\\ana")),
        ("[2001:db8::1]:2222", place(Ssh, "2001:db8::1", 2222, "")),
        ("ana@2001:db8::1", place(Ssh, "2001:db8::1", None, "ana")),
        ("  ssh   ana@web  ", place(Ssh, "web", None, "ana")),
        ("SSH web", place(Ssh, "web", None, "")),
        ("sftp -P 2222 ana@web", place(Sftp, "web", 2222, "ana")),
        ("telnet switch 2323", place(Telnet, "switch", 2323, "")),
        ("telnet -l ana switch", place(Telnet, "switch", None, "ana")),
        ("rlogin ana@old", place(Rlogin, "old", None, "ana")),
        ("ftp files:2121", place(Ftp, "files", 2121, "")),
        ("vnc desk:1", place(Vnc, "desk", 5901, "")),
        ("vnc desk 5902", place(Vnc, "desk", 5902, "")),
        ("rdp CORP\\ana@desk:3390", place(Rdp, "desk", 3390, "CORP\\ana")),
        ("mosh --ssh=\"ssh -p 2222\" ana@web", place(Mosh, "web", 2222, "ana")),
        ("ssh://ana@web:2222/", place(Ssh, "web", 2222, "ana")),
        ("ssh://ana;fingerprint=x@web", place(Ssh, "web", None, "ana")),
        ("ssh://a%40b@[::1]:22", place(Ssh, "::1", None, "a@b")),
        ("sftp://ana@web/srv/my%20files", place(Sftp, "web", None, "ana")),
        ("ftp://files", place(Ftp, "files", None, "")),
        ("vnc://desk:5901", place(Vnc, "desk", 5901, "")),
        ("rdp://ana@desk", place(Rdp, "desk", None, "ana")),
        ("rdp://full%20address=s:desk:3390&audiomode=i:2", place(Rdp, "desk", 3390, "")),
        ("telnet://switch:23", place(Telnet, "switch", None, "")),
        ("https://example.com:8443/a?b", place(Browser, "https://example.com:8443/a?b", None, "")),
    ] {
        assert_eq!(typed(text), expected, "{text}");
    }
    assert_eq!(
        parse_quick_connect("sftp://web/srv/my%20files").unwrap().host.options.remote_folder.unwrap(),
        "/srv/my files"
    );
    assert_eq!(parse_quick_connect("ana@web").unwrap().host.label, "ana@web");
    assert_eq!(parse_quick_connect("ftps://files").unwrap().host.extra["security"], "implicit");
}

#[test]
fn quick_connect_understands_ssh_options() {
    let q = parse_quick_connect(
        "ssh -AC -i 'C:\\my keys\\id' -J ops@gate:2200,inner -L 8080:localhost:80 -D 1080 -R 9000:db:5432 \
         -o ServerAliveInterval=15 -o StrictHostKeyChecking=no -NfL 81:b:82 ana@web tail -f 'a b.log'",
    )
    .unwrap();
    let o = &q.host.options;
    assert_eq!((o.agent_forwarding, o.compression, o.keepalive_secs), (Some(true), Some(true), Some(15)));
    assert_eq!(o.command.as_deref(), Some("tail -f a b.log"));
    assert_eq!(o.key.as_ref(), Some(&q.keys[0].id));
    assert_eq!(q.keys[0].path.as_deref(), Some("C:\\my keys\\id"));
    let hops: Vec<_> = q.hops.iter().map(|h| (h.address.as_str(), h.options.port)).collect();
    assert_eq!(hops, [("gate", Some(2200)), ("inner", None)]);
    assert_eq!(o.jump.as_ref().unwrap(), &[q.hops[0].id.clone(), q.hops[1].id.clone()]);
    let kinds: Vec<_> = q.forwards.iter().map(|f| (f.kind, f.bind_port, f.target_port)).collect();
    assert_eq!(
        kinds,
        [
            (ForwardKind::Local, 8080, 80),
            (ForwardKind::Dynamic, 1080, 0),
            (ForwardKind::Remote, 9000, 5432),
            (ForwardKind::Local, 81, 82)
        ]
    );
    assert!(q.forwards.iter().all(|f| f.host == q.host.id));
    assert!(q.warnings.iter().any(|w| w.contains("StrictHostKeyChecking")), "{:?}", q.warnings);
}

#[test]
fn quick_connect_can_ask_for_untrusted_x11() {
    let o = parse_quick_connect("ssh -X -o ForwardX11Trusted=no ana@web").unwrap().host.options;
    assert_eq!((o.x11_forwarding, o.x11_untrusted), (Some(true), Some(true)));
    // An explicit yes stays, so it wins over a setting that asks for untrusted.
    // False says the same as no, as the importer reads it.
    let o = parse_quick_connect("ssh -X -o ForwardX11Trusted=false ana@web").unwrap().host.options;
    assert_eq!(o.x11_untrusted, Some(true));
    let o = parse_quick_connect("ssh -X -o ForwardX11Trusted=yes ana@web").unwrap().host.options;
    assert_eq!(o.x11_untrusted, Some(false));
}

#[test]
fn quick_connect_takes_options_after_the_host_and_stops_at_the_command() {
    let q = parse_quick_connect("ssh web -p 2222 ls -p").unwrap();
    assert_eq!((q.host.options.port, q.host.options.command.as_deref()), (Some(2222), Some("ls -p")));
    let q = parse_quick_connect("ssh web -- ls -p").unwrap();
    assert_eq!(q.host.options.command.as_deref(), Some("ls -p"));
    let q = parse_quick_connect("mosh -p 60001 ana@web -- tmux a").unwrap();
    assert_eq!(
        (q.host.extra["mosh_port"].as_str(), q.host.options.command.as_deref()),
        ("60001", Some("tmux a"))
    );
}

#[test]
fn quick_connect_understands_serial_ports() {
    let s = parse_quick_connect("serial COM3 115200").unwrap().host.serial.unwrap();
    assert_eq!((s.port.as_str(), s.baud, s.data_bits, s.stop_bits), ("COM3", 115_200, 8, 1));
    let s = parse_quick_connect("serial /dev/ttyUSB0 9600 7E2").unwrap().host.serial.unwrap();
    assert_eq!(
        (s.port.as_str(), s.data_bits, s.parity.as_str(), s.stop_bits),
        ("/dev/ttyUSB0", 7, "even", 2)
    );
    for bad in ["serial", "serial COM3 fast", "serial COM3 9600 9X9"] {
        assert!(parse_quick_connect(bad).is_err(), "{bad}");
    }
}

#[test]
fn quick_connect_refuses_what_it_cannot_use() {
    for bad in [
        "",
        "   ",
        "ssh",
        "ssh -p",
        "ssh -p 0 web",
        "ssh -p 70000 web",
        "web:99999",
        "ssh -Z web",
        "ssh 'a b'",
        "ssh -- -oProxyCommand=evil",
        "-oProxyCommand=evil",
        "ssh://-oProxyCommand=evil",
        "ssh://",
        "ssh://%2doops",
        "gopher://x",
        "telnet",
        "telnet a b c",
        "[::1",
        "[::1]x",
        "\"open",
        "ssh -L nonsense web",
        "ssh -l -x web",
        "ssh -o Port web",
        "ssh://web extra",
    ] {
        assert!(parse_quick_connect(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn passwords_in_addresses_are_dropped_and_never_shown() {
    for text in
        ["ssh://ana:hunter2@web", "ana:hunter2@web", "ssh ana:hunter2@web", "ssh://ana:hunter2@[::1]:22"]
    {
        let q = parse_quick_connect(text).unwrap();
        assert_eq!(q.host.options.username.as_deref(), Some("ana"), "{text}");
        assert!(!format!("{q:?}").contains("hunter2"), "{text}");
        assert_eq!(q.warnings.len(), 1, "{text}");
    }
    for text in [
        "ssh://ana:hunter2/x@web",
        "ssh://ana:hunter2@web:bad",
        "ana:hunter2@web:bad",
        "ssh -J a:hunter2@x:bad web",
    ] {
        let e = parse_quick_connect(text).unwrap_err().to_string();
        assert!(!e.contains("hunter2"), "{e}");
    }
    let q = parse_quick_connect("ssh -J ops:hunter2@gate web").unwrap();
    assert!(!format!("{q:?}").contains("hunter2"));
    let q = parse_quick_connect("https://ana:hunter2@example.com/x").unwrap();
    assert_eq!(q.host.address, "https://example.com/x");
}

#[test]
fn links_lead_back_to_the_same_place() {
    for text in [
        "ssh://ana@web.example.com:2222",
        "ssh://web",
        "ssh://a%40b%20c@[2001:db8::1]:2222",
        "sftp://ana@web/srv/my%20files",
        "ftps://files",
        "telnet://switch:2323",
        "mosh://ana@web",
        "rdp://CORP%5Cana@desk",
        "vnc://desk:5901",
        "https://example.com/a",
    ] {
        let host = parse_quick_connect(text).unwrap().host;
        assert_eq!(share_link(&host).as_deref(), Some(text));
    }
}

#[test]
fn links_hold_no_secrets_and_only_go_where_they_can() {
    let mut host = parse_quick_connect("ssh://ana@web").unwrap().host;
    host.options.password = Some("vault:web".parse().unwrap());
    assert_eq!(share_link(&host).unwrap(), "ssh://ana@web");
    host.options.port = Some(22);
    assert_eq!(share_link(&host).unwrap(), "ssh://ana@web");
    host.address = "a b".into();
    assert_eq!(share_link(&host), None);
    for protocol in [Protocol::Shell, Protocol::Wsl, Protocol::File, Protocol::Serial, Protocol::S3] {
        assert_eq!(share_link(&Host { protocol, address: "x".into(), ..Host::default() }), None);
    }
    let site = Host { protocol: Protocol::Browser, address: "https://a:b@x/".into(), ..Host::default() };
    assert_eq!(share_link(&site), None);
}

#[test]
fn reopening_after_an_update_keeps_the_profile_but_never_repeats_an_action() {
    let args = |a: &[&str]| a.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
    let here = std::env::current_dir().unwrap();
    let kept = kept_options(args(&["--profile", "sg", "--run-macro", "deploy", "--dpi=144", "backup.sh"]));
    assert_eq!(
        kept,
        vec!["--profile".into(), here.join("sg").into_os_string(), "--dpi".into(), "144".into()]
    );
    let kept = kept_options(args(&["--profile=p", "--exec", "ls", "--export", "out"]));
    assert_eq!(kept, vec!["--profile".into(), here.join("p").into_os_string()]);
    assert!(kept_options(args(&["--profile"])).is_empty(), "an option without its value is left out");
    // What belongs to a connection or to another option is never taken for a profile.
    assert!(kept_options(args(&["ssh", "host", "--profile=x"])).is_empty());
    assert!(kept_options(args(&["--exec", "--profile=x"])).is_empty());
}
#[test]
fn comparisons_resolve_both_local_paths_at_the_caller() {
    let right = std::env::current_dir().unwrap().join("two words");
    for flag in ["--compare-files", "--compare-folders"] {
        assert!(!error(&[flag, "a"]).is_empty());
        assert!(!error(&[flag, "a", ""]).is_empty());
        let left = std::env::current_dir().unwrap().join("ação 一");
        let action = parse(&[flag, "ação 一", right.to_str().unwrap()]).unwrap().action;
        assert_eq!(
            action,
            if flag == "--compare-files" {
                Action::CompareFiles(left, right.clone())
            } else {
                Action::CompareFolders(left, right.clone())
            }
        );
    }
}

#[tokio::test]
async fn local_comparisons_read_the_given_inputs_and_report_missing_files() {
    use shellglow_core::tools::{Cancel, run};
    use std::fs;
    let temp = std::env::temp_dir().join(new_id());
    let left = temp.join("left side");
    let right = temp.join("右");
    fs::create_dir_all(&left).unwrap();
    fs::create_dir(&right).unwrap();
    let first = left.join("ação.txt");
    let second = right.join("ação.txt");
    fs::write(&first, "before\n").unwrap();
    fs::write(&second, "after\n").unwrap();
    let stop = Cancel::new();
    let files = run::run("diff", first.to_str().unwrap(), second.to_str().unwrap(), &stop).await.unwrap();
    assert!(files.contains("-before") && files.contains("+after"), "{files}");
    let folders = run::run("folders", left.to_str().unwrap(), right.to_str().unwrap(), &stop).await.unwrap();
    assert!(folders.contains("ação.txt"), "{folders}");
    assert_eq!(fs::read_to_string(&first).unwrap(), "before\n");
    fs::remove_file(&second).unwrap();
    assert!(run::run("diff", first.to_str().unwrap(), second.to_str().unwrap(), &stop).await.is_err());
    fs::remove_dir_all(&temp).unwrap();
}
