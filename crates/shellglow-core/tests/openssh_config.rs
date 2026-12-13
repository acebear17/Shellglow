// SPDX-License-Identifier: GPL-3.0-only
//! OpenSSH configurations read from files: includes, limits, the live inventory, importing and exporting,
//! and agreement with `ssh -G` where OpenSSH is installed. Only controlled fixtures are read, and nothing
//! in them is ever run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::export::Bundle;
use shellglow_core::import::{
    COMMENTS, ExportNoteKind, INACTIVE, PRESERVED, export_ssh_config_with_notes, import_ssh_config,
    import_ssh_config_from, is_hidden, merge,
};
use shellglow_core::model::Host;
use shellglow_core::openssh::Restrictions;
use shellglow_core::openssh::source::{FROM_FILE, FROM_LINE, FROM_NAME, watch};
use shellglow_core::openssh::system;
use shellglow_core::openssh::{
    Code, Config, Context, Limits, LoadError, LoadOptions, LocalSource, Mode, Request, Severity, Sources,
    resolve,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/openssh")
}

fn cx(home: &Path) -> Context {
    Context {
        local_user: Some("fixture-user".into()),
        home: Some(home.to_path_buf()),
        local_host: Some("fixture.example.org".into()),
        uid: Some(1000),
        ..Context::default()
    }
}

/// A folder of its own for one test, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("shellglow-openssh-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join(".ssh")).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
    fn load(&self) -> Result<Config, LoadError> {
        Config::load(&self.0.join(".ssh/config"), &LoadOptions::user(&self.0))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn has(config: &Config, code: Code, part: &str) -> bool {
    config.diagnostics.iter().any(|d| d.code == code && d.message.contains(part))
}

// ---- includes ----

#[test]
fn nested_includes_are_read_in_order_with_their_origins() {
    let home = fixtures().join("home");
    let config = Config::load(&home.join(".ssh/config"), &LoadOptions::user(&home)).unwrap();
    let files: Vec<String> =
        config.files.iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(
        files,
        ["config", "10-team.conf", "20-db.conf", "nested.conf", "deeper.conf", "conditional.conf"]
    );
    assert_eq!(config.files[4].depth, 2);
    assert!(has(&config, Code::IncludeMissing, "missing/*.conf"));
    let mut source = LocalSource::user(&home, cx(&home));
    source.refresh();
    let names: Vec<&str> = source.hosts().iter().map(|h| h.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "bastion01",
            "conditional",
            "db1",
            "deeper-host",
            "nested-host",
            "production-web01",
            "secret.internal",
            "team-alpha",
            "web01"
        ]
    );
    let db = source.host("db1").unwrap();
    assert!(db.file.ends_with("20-db.conf"));
    assert_eq!(db.line, 1);
    // An included file inside a Host block only applies where the block does.
    let conditional = source.resolve(&Request::host("conditional")).unwrap();
    assert_eq!(conditional.user(), Some("conditional-user"));
    assert_eq!(source.resolve(&Request::host("other")).unwrap().user(), Some("fixture-user"));
    let team = source.resolve(&Request::host("team-alpha")).unwrap();
    let user = team.origin("user").unwrap().place().unwrap();
    assert!(user.file.ends_with("10-team.conf") && user.inherited);
    assert_eq!(user.block.header, "team-*");
}

#[test]
fn a_host_resolves_like_the_documentation_example() {
    let home = fixtures().join("home");
    let mut source = LocalSource::user(&home, cx(&home));
    source.refresh();
    let e = source.resolve(&Request::host("production-web01")).unwrap();
    assert_eq!((e.hostname(), e.port(), e.user()), ("10.10.20.15", 2222, Some("administrator")));
    assert_eq!(e.value("proxyjump"), Some("bastion01"));
    let keys: Vec<&str> = e.values("identityfile").iter().map(|v| v.first()).collect();
    let home_text = home.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    let expected = ["production_ed25519", "fallback_ed25519"].map(|k| format!("{home_text}/.ssh/{k}"));
    assert_eq!(keys, expected);
    assert_eq!(e.values("localforward").len(), 2);
    // Set by `Match host`, which sees the substituted name.
    assert_eq!(e.value("compression"), Some("yes"));
    assert!(e.get("compression").unwrap().is_inherited());
    // `Match exec` is never run and its block never applies.
    assert_ne!(e.port(), 1);
    assert!(e.unevaluated.iter().any(|u| u.block.header.starts_with("exec")));
    assert!(!Path::new("shellglow-match-exec-must-not-run").exists());
    let key = e.get("identityfile").unwrap();
    assert_eq!(key.values[0].origin.place().unwrap().line, 12);
    let control = format!("{home_text}/.ssh/cm-administrator@10.10.20.15:2222");
    assert_eq!(e.values("controlpath")[0].expanded, [control]);
    assert_eq!(source.resolve(&Request::host("db1")).unwrap().port(), 5022);
    assert_eq!(source.resolve(&Request::host("x.internal")).unwrap().user(), Some("ops"));
    assert_eq!(source.resolve(&Request::host("secret.internal")).unwrap().user(), Some("fixture-user"));
}

#[test]
fn include_cycles_stop_and_are_reported() {
    let home = fixtures().join("cycle");
    let config = Config::load(&home.join(".ssh/config"), &LoadOptions::user(&home)).unwrap();
    assert!(has(&config, Code::IncludeCycle, "a.conf"));
    let names: Vec<String> = config.declared().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["b", "a", "top"]);
}

#[test]
fn includes_outside_the_approved_folders_are_not_read() {
    let f = Folder::new("outside");
    let outside = f.write("elsewhere/secret.conf", "Host leaked\n HostName leaked.example\n");
    f.write(".ssh/inner.conf", "Host inner\n");
    let quoted = outside.display().to_string().replace('\\', "\\\\");
    f.write(".ssh/config", format!("Include \"{quoted}\"\nInclude inner.conf\nHost kept\n"));
    let config = f.load().unwrap();
    assert!(has(&config, Code::IncludeOutside, "secret.conf"), "{:#?}", config.diagnostics);
    let names: Vec<String> = config.declared().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["inner", "kept"]);
    // A wildcard never lists a folder outside either.
    let folder = f.0.join("elsewhere").display().to_string().replace('\\', "\\\\");
    f.write(".ssh/config", format!("Include \"{folder}/*.conf\"\n"));
    assert!(has(&f.load().unwrap(), Code::IncludeOutside, "approved"));
    // Climbing out is seen too, and a path on another computer is refused without being looked at.
    for away in ["../elsewhere/secret.conf", "conf.d/../../elsewhere/*.conf", "//server.invalid/share/x.conf"]
    {
        f.write(".ssh/config", format!("Include {away}\nHost kept\n"));
        let started = std::time::Instant::now();
        let config = f.load().unwrap();
        assert!(has(&config, Code::IncludeOutside, "approved"), "{away}: {:#?}", config.diagnostics);
        assert_eq!(config.files.len(), 1);
        assert!(started.elapsed() < Duration::from_secs(1), "{away} was looked at");
    }
    // A file from somewhere else follows nothing at all.
    let untrusted = Config::load(&f.0.join(".ssh/config"), &LoadOptions::untrusted()).unwrap();
    assert!(untrusted.diagnostics.iter().all(|d| d.code == Code::IncludeNotFollowed));
    assert_eq!(untrusted.files.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_approved_folders_is_not_followed() {
    let f = Folder::new("link");
    f.write("elsewhere/x.conf", "Host leaked\n");
    std::os::unix::fs::symlink(f.0.join("elsewhere/x.conf"), f.0.join(".ssh/x.conf")).unwrap();
    f.write(".ssh/config", "Include x.conf\n");
    assert!(has(&f.load().unwrap(), Code::IncludeOutside, "x.conf"));
}

#[test]
fn limits_hold() {
    let f = Folder::new("limits");
    for i in 0..20 {
        f.write(&format!(".ssh/d{i}.conf"), format!("Include d{}.conf\nHost h{i}\n", i + 1));
    }
    f.write(".ssh/d20.conf", "Host last\n");
    f.write(".ssh/config", "Include d0.conf\n");
    let path = f.0.join(".ssh/config");
    let config = f.load().unwrap();
    assert!(has(&config, Code::IncludeDepth, "16 deep"));
    assert!(config.files.len() <= 17);
    let with = |limits| LoadOptions { limits, ..LoadOptions::user(&f.0) };
    let config = Config::load(&path, &with(Limits { files: 3, ..Limits::default() })).unwrap();
    assert!(has(&config, Code::TooManyFiles, "3 files"));
    let small = with(Limits { file_bytes: 8, ..Limits::default() });
    assert!(matches!(Config::load(&path, &small), Err(LoadError::TooLarge(..))));
    f.write(".ssh/big.conf", "#".repeat(200));
    f.write(".ssh/config", "Include big.conf\n");
    let config = Config::load(&path, &with(Limits { file_bytes: 100, ..Limits::default() })).unwrap();
    assert!(has(&config, Code::TooLarge, "big.conf"));
    let config = Config::load(&path, &with(Limits { total_bytes: 100, ..Limits::default() })).unwrap();
    assert!(has(&config, Code::TooLarge, "together"));
}

#[test]
fn encodings_and_missing_files() {
    let f = Folder::new("encoding");
    assert!(matches!(f.load(), Err(LoadError::Missing(_))));
    f.write(".ssh/latin.conf", b"Host caf\xe9\n");
    f.write(".ssh/config", "Include latin.conf\nHost ok\n");
    let config = f.load().unwrap();
    assert!(config.diagnostics.iter().any(|d| d.code == Code::Encoding && d.severity == Severity::Error));
    assert_eq!(config.declared().len(), 1);
    f.write(".ssh/config", b"\xff\xfeH\0o\0s\0t\0 \0a\0\n\0");
    assert!(matches!(f.load(), Err(LoadError::Encoding(_))));
    f.write(".ssh/config", "\u{feff}Host bom\r\n HostName bom.example\r\n");
    let config = f.load().unwrap();
    assert_eq!(config.declared()[0].name, "bom");
}

#[test]
fn unicode_folders_and_names() {
    let f = Folder::new("ünïcødé föld");
    f.write(".ssh/conf.d/é-tëam.conf", "Host tëam\n HostName tëam.example\n");
    f.write(".ssh/config", "Include conf.d/*.conf\n");
    let config = f.load().unwrap();
    assert_eq!(config.declared()[0].name, "tëam");
    let e = resolve(&config, &Request::host("tëam"), &cx(&f.0), Mode::OpenSsh);
    assert!(e.origin("hostname").unwrap().place().unwrap().file.ends_with("é-tëam.conf"));
}

#[cfg(windows)]
#[test]
fn windows_absolute_paths_are_followed_inside_the_approved_folders() {
    let f = Folder::new("windows");
    let inner = f.write(".ssh/inner.conf", "Host inner\n");
    f.write(".ssh/config", format!("Include \"{}\"\n", inner.display().to_string().replace('\\', "\\\\")));
    assert_eq!(f.load().unwrap().declared()[0].name, "inner");
}

// ---- live inventory ----

#[test]
fn a_source_reports_changes_and_keeps_the_last_valid_reading() {
    let f = Folder::new("source");
    f.write(".ssh/conf.d/team.conf", "Host team\n User a\n");
    f.write(".ssh/config", "Include conf.d/*.conf\nHost web\n Port 22\nHost db\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    assert!(!source.status().loaded);
    let first = source.refresh();
    assert_eq!(first.added, ["db", "team", "web"]);
    assert!(!source.changed_on_disk());
    f.write(".ssh/config", "Include conf.d/*.conf\nHost web\n Port 2222\nHost new\n");
    f.write(".ssh/conf.d/other.conf", "Host other\n");
    assert!(source.changed_on_disk());
    let next = source.refresh();
    assert_eq!(next.added, ["new", "other"]);
    assert_eq!(next.removed, ["db"]);
    assert_eq!(next.modified, ["web"]);
    // Broken: the last valid reading stays.
    f.write(".ssh/config", "Host broken\n User \"unclosed\n");
    let broken = source.refresh();
    assert!(broken.kept_previous && broken.error.is_some() && !broken.diagnostics.is_empty());
    assert!(source.host("web").is_some() && source.host("broken").is_none());
    let status = source.status();
    assert!(status.using_previous && status.last_error.is_some());
    assert_eq!(status.generation, 2);
    // Gone: also kept.
    std::fs::remove_file(f.0.join(".ssh/config")).unwrap();
    let gone = source.refresh();
    assert!(gone.kept_previous && gone.error.as_deref().unwrap().contains("does not exist"));
    assert_eq!(source.hosts().len(), 4);
    // The person's files are never written.
    assert!(!f.0.join(".ssh/config").exists());
}

#[test]
fn reconciling_never_matches_hosts_made_by_hand() {
    let f = Folder::new("reconcile");
    f.write(".ssh/config", "Host web\nHost mine\nHost fresh\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    let path = source.path().to_string_lossy().into_owned();
    let from_here = |id: &str, name: &str| {
        let extra = [(FROM_FILE.to_string(), path.clone()), (FROM_NAME.to_string(), name.to_string())];
        Host { id: id.into(), label: name.into(), extra: extra.into_iter().collect(), ..Host::default() }
    };
    let by_hand = Host { id: "3".into(), label: "mine".into(), ..Host::default() };
    let r = source.reconcile(&[from_here("1", "web"), from_here("2", "old"), by_hand]);
    assert_eq!(r.present, [("1".to_string(), "web".to_string())]);
    assert_eq!(r.orphaned, [("2".to_string(), "old".to_string())]);
    assert_eq!(r.clashes, [("3".to_string(), "mine".to_string())]);
    assert_eq!(r.new, ["fresh"]);
}

#[test]
fn sources_are_listed_and_resolved_in_order() {
    let (a, b) = (Folder::new("sources-a"), Folder::new("sources-b"));
    a.write(".ssh/config", "Host shared\n User a\n");
    b.write(".ssh/config", "Host shared\n User b\nHost only-b\n");
    let source = |id: &str, f: &Folder| {
        LocalSource::new(id, &f.0.join(".ssh/config"), LoadOptions::user(&f.0), cx(&f.0))
    };
    let mut sources = Sources::default();
    sources.add(source("a", &a));
    sources.add(source("b", &b));
    assert_eq!(sources.refresh_all().len(), 2);
    let (id, e) = sources.resolve(&Request::host("shared")).unwrap();
    assert_eq!((id.as_str(), e.user()), ("a", Some("a")));
    assert_eq!(sources.resolve(&Request::host("only-b")).unwrap().0, "b");
    assert!(sources.resolve(&Request::host("nobody")).is_none());
    assert_eq!(sources.list().iter().map(|s| s.hosts).collect::<Vec<_>>(), [1, 2]);
    assert!(sources.remove("a").is_some());
    assert_eq!(sources.list().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watched_source_reports_a_change_once_it_settles() {
    let f = Folder::new("watch");
    f.write(".ssh/config", "Host one\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    let source = Arc::new(Mutex::new(source));
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let task = watch(source.clone(), Duration::from_millis(50), Duration::from_millis(150), tell);
    tokio::time::sleep(Duration::from_millis(100)).await;
    f.write(".ssh/config", "Host one\nHost two\n");
    let changes = tokio::time::timeout(Duration::from_secs(20), told.recv()).await.unwrap().unwrap();
    assert_eq!(changes.added, ["two"]);
    drop(told);
    tokio::time::timeout(Duration::from_secs(20), task).await.unwrap().unwrap();
}

// ---- importing and exporting ----

/// Imported again, a host gets the directives the file gained. What it had stays, so a changed value isn't taken.
#[test]
fn importing_again_adds_the_directives_a_host_lacked() {
    use shellglow_core::import::merge;
    let mut all = shellglow_core::export::Bundle::default();
    merge(&mut all, import_ssh_config("Host web\n HostName 10.0.0.1\n IPQoS lowdelay\n SendEnv LANG\n"));
    let more = "Host web\n HostName 10.0.0.1\n IPQoS throughput\n SendEnv LANG\n SendEnv EDITOR\n \
        RekeyLimit 1G\n LocalCommand echo hi\n";
    let report = merge(&mut all, import_ssh_config(more));
    assert_eq!((all.hosts.len(), report.updated.len()), (1, 1), "{report:?}");
    let kept: Vec<&str> = all.hosts[0].extra[PRESERVED].lines().collect();
    assert_eq!(kept, ["IPQoS lowdelay", "SendEnv LANG", "SendEnv EDITOR", "RekeyLimit 1G"]);
    assert_eq!(all.hosts[0].extra[INACTIVE], "LocalCommand echo hi");
    let report = merge(&mut all, import_ssh_config(more));
    assert_eq!((report.updated.len(), report.skipped.len()), (0, 1), "{report:?}");
}

#[test]
fn an_import_from_files_keeps_provenance_and_what_has_no_field() {
    let home = fixtures().join("home");
    let config = Config::load(&home.join(".ssh/config"), &LoadOptions::user(&home)).unwrap();
    let found = import_ssh_config_from(&config, &cx(&home));
    let web = found.hosts.iter().find(|h| h.label == "production-web01").unwrap();
    assert!(web.extra[FROM_FILE].ends_with("config"));
    assert_eq!(web.extra[FROM_LINE], "7");
    assert_eq!(web.extra[FROM_NAME], "production-web01");
    assert_eq!(web.extra[COMMENTS], "The production web server.");
    assert_eq!(web.extra["aliases"], "web01");
    let kept = &web.extra[PRESERVED];
    assert!(kept.contains("IdentityFile ~/.ssh/fallback_ed25519"), "{kept}");
    assert!(kept.contains("ControlMaster auto") && kept.contains("SendEnv LANG LC_*"));
    assert!(!kept.lines().any(|l| l.starts_with("LocalCommand")), "{kept}");
    assert!(web.extra[INACTIVE].contains("LocalCommand echo connected to %n"));
    let team = found.hosts.iter().find(|h| h.label == "team-alpha").unwrap();
    assert!(team.extra[FROM_FILE].ends_with("10-team.conf"));
    let warnings = found.warnings.join("\n");
    for part in ["Match exec", "LocalCommand", "controlmaster"] {
        assert!(warnings.contains(part), "{part}: {warnings}");
    }
    // A hop of its own resolves through the same files.
    let hop = found.hosts.iter().find(|h| h.label == "bastion01").unwrap();
    assert!(!is_hidden(hop));
    assert_eq!(web.options.jump.as_ref().unwrap(), &vec![hop.id.clone()]);
}

#[test]
fn a_round_trip_keeps_directives_and_reports_what_it_cannot() {
    let text = "# Front end\nHost web www\n HostName web.example\n IdentityFile ~/.ssh/a\n IdentityFile ~/.ssh/b\n\
        LocalForward 80 h:80\n LocalForward 81 h:81\n LocalForward /run/a.sock /run/b.sock\n ServerAliveCountMax 5\n\
        LocalCommand notify-send %n\n CustomThing \"a b\"\n";
    let mut bundle = Bundle::default();
    merge(&mut bundle, import_ssh_config(text));
    let out = export_ssh_config_with_notes(&bundle);
    let text = &out.text;
    assert!(text.contains("# Front end\nHost web www\n"), "{text}");
    for line in [
        "IdentityFile ~/.ssh/a",
        "IdentityFile ~/.ssh/b",
        "LocalForward /run/a.sock /run/b.sock",
        "ServerAliveCountMax 5",
        "CustomThing \"a b\"",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(!text.lines().any(|l| l.trim_start().starts_with("LocalCommand")), "{text}");
    assert!(
        out.notes.iter().any(|n| n.kind == ExportNoteKind::Inactive && n.detail.contains("LocalCommand"))
    );
    let again = import_ssh_config(text);
    assert_eq!(again.hosts[0].extra[PRESERVED], bundle.hosts[0].extra[PRESERVED]);
    assert_eq!(again.forwards.len(), 2);
}

#[test]
fn kept_lines_can_never_open_a_block_or_run_a_program() {
    let mut host = Host { id: "h".into(), label: "h".into(), address: "1.2.3.4".into(), ..Host::default() };
    let lines = [
        "Host *",
        "Match all",
        "Include /etc/passwd",
        "ProxyCommand evil",
        "KnownHostsCommand evil",
        "X\u{0}Y z",
        "LogLevel ERROR",
    ];
    host.extra.insert(PRESERVED.into(), lines.join("\n"));
    let out = export_ssh_config_with_notes(&Bundle { hosts: vec![host], ..Bundle::default() });
    assert!(out.text.contains("LogLevel ERROR"));
    for bad in ["Host *", "Match", "Include", "evil", "XY"] {
        assert!(!out.text.contains(bad), "{bad}: {}", out.text);
    }
    assert_eq!(out.notes.iter().filter(|n| n.kind == ExportNoteKind::Omitted).count(), 6);
}

// ---- agreement with OpenSSH ----

/// `ssh -G` for a controlled fixture: the settings it prints.
fn ssh_g(ssh: &Path, config: &Path, host: &str) -> Option<Vec<(String, String)>> {
    let out = std::process::Command::new(ssh)
        .args(["-G", "-F"])
        .arg(config)
        .arg(host)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        eprintln!("{}", String::from_utf8_lossy(&out.stderr));
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Some(text.lines().filter_map(|l| l.split_once(' ')).map(|(k, v)| (k.into(), v.into())).collect())
}

#[test]
fn resolution_agrees_with_ssh_g() {
    let Some(client) = system::locate(std::env::var_os("PATH").as_deref()) else {
        eprintln!("ssh is not installed; nothing compared");
        return;
    };
    // Canonical, without Windows' `\\?\` mark, which ssh can't open.
    let path = std::fs::canonicalize(fixtures().join("compare/config")).unwrap();
    let path = PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\").to_string());
    let config = Config::load(&path, &LoadOptions::untrusted()).unwrap();
    assert!(!config.has_errors(), "{:#?}", config.diagnostics);
    let plain = |s: &str| s.replace(['[', ']'], "").to_lowercase();
    let mut compared = 0;
    for host in
        ["alpha", "beta", "beta-alias", "x.lab", "gamma.lab", "delta", "epsilon", "Upper", "upper", "other"]
    {
        let Some(theirs) = ssh_g(&client.program, &path, host) else {
            panic!("ssh -G failed for {host}");
        };
        compared += 1;
        let get = |key: &str| -> Vec<String> {
            theirs.iter().filter(|(k, _)| k == key).map(|(_, v)| plain(v)).collect()
        };
        let ours = resolve(&config, &Request::host(host), &Context::default(), Mode::OpenSsh);
        assert_eq!(get("hostname"), [plain(ours.hostname())], "hostname of {host}");
        assert_eq!(get("port"), [ours.port().to_string()], "port of {host}");
        let user: Vec<&str> = theirs.iter().filter(|(k, _)| k == "user").map(|(_, v)| v.as_str()).collect();
        assert_eq!(user, [ours.user().unwrap_or_default()], "user of {host}");
        let jump: Vec<String> = ours.value("proxyjump").map(plain).into_iter().collect();
        assert_eq!(get("proxyjump"), jump, "proxyjump of {host}");
        let forwards: Vec<String> =
            ours.values("localforward").iter().map(|v| plain(&v.args.join(" "))).collect();
        assert_eq!(get("localforward"), forwards, "forwards of {host}");
    }
    eprintln!("compared {compared} hosts with {}", client.program.display());
}

#[test]
fn the_system_client_reads_a_plan_as_meant_for_the_host_and_its_jump_host() {
    let Some(client) = system::locate(std::env::var_os("PATH").as_deref()) else {
        eprintln!("ssh is not installed; nothing compared");
        return;
    };
    let text = "Host web\n HostName web.internal\n User ops\n ProxyJump edge\n ForwardAgent yes\n\
                Host edge\n HostName edge.example\n User gate\n ForwardAgent yes\n Ciphers aes128-ctr,aes256-ctr\n\
                Host cmd\n ProxyCommand \"my proxy\" --to '%h' %p\n";
    let config = Config::parse_text(text, "plan");
    let of = |name: &str| resolve(&config, &Request::host(name), &Context::detached(), Mode::OpenSsh);
    let rules = Restrictions {
        system_client: true,
        agent_forwarding: Some(false),
        ciphers: Some(vec!["aes256-gcm@openssh.com".into(), "aes256-ctr".into()]),
        ..Restrictions::default()
    };
    let auth = system::Authorisation { run_local_commands: true };
    let written = |name: &str| {
        let e = of(name);
        let plan = system::plan(&e, &system::jumps(&e, |r| of(&r.host)), &rules, auth, None).unwrap();
        plan.write_config(&std::env::temp_dir()).unwrap()
    };
    let file = written("web");
    // Without the `-o` options: the client passes a jump host only the file.
    let (Some(web), Some(edge)) =
        (ssh_g(&client.program, file.path(), "web"), ssh_g(&client.program, file.path(), "edge"))
    else {
        panic!("ssh refused the planned file");
    };
    let get = |list: &[(String, String)], key: &str| {
        list.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default()
    };
    assert_eq!(get(&web, "hostname"), "web.internal");
    assert_eq!(get(&web, "user"), "ops");
    assert_eq!(get(&web, "proxyjump"), "edge");
    assert_eq!(get(&web, "ciphers"), "aes256-gcm@openssh.com,aes256-ctr");
    assert_eq!(get(&edge, "hostname"), "edge.example");
    assert_eq!(get(&edge, "user"), "gate");
    assert_eq!(get(&edge, "proxyjump"), "");
    assert_eq!(get(&edge, "ciphers"), "aes256-ctr");
    for list in [&web, &edge] {
        assert_eq!(get(list, "forwardagent"), "no");
    }
    let file = written("cmd");
    let cmd = ssh_g(&client.program, file.path(), "cmd").unwrap();
    assert_eq!(get(&cmd, "proxycommand"), "\"my proxy\" --to '%h' %p");
}

/// The matrix in the documentation is the catalogue, so it can't claim more than the code does. Run with
/// `SHELLGLOW_WRITE_DOCS=1` to write it.
#[test]
fn the_documented_matrix_is_the_catalogue() {
    use shellglow_core::openssh::directives::CATALOGUE;
    const START: &str = "<!-- matrix:start -->\n";
    const END: &str = "<!-- matrix:end -->";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/openssh-compatibility.md");
    let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let mut table = String::from(
        "| Directive | Support | Runs a program | Policy key | What Shellglow does |\n|---|---|---|---|---|\n",
    );
    for d in CATALOGUE {
        let policy = match d.policy {
            Some(key) => format!("`{key}`"),
            None if d.executable => "`ssh_config.local_commands`".into(),
            None => String::new(),
        };
        let runs = if d.executable { "yes" } else { "" };
        table += &format!("| `{}` | {} | {runs} | {policy} | {} |\n", d.name, d.support.word(), d.note);
    }
    let (head, rest) = text.split_once(START).unwrap();
    let (_, tail) = rest.split_once(END).unwrap();
    let wanted = format!("{head}{START}{table}{END}{tail}");
    if std::env::var_os("SHELLGLOW_WRITE_DOCS").is_some() {
        std::fs::write(&path, &wanted).unwrap();
    } else {
        assert!(text == wanted, "run this test with SHELLGLOW_WRITE_DOCS=1 to refresh the matrix");
    }
}

// ---- findings from review ----

#[test]
fn a_wildcard_that_cannot_be_read_whole_is_an_error_not_a_part() {
    let f = Folder::new("wildcards");
    for i in 0..5 {
        f.write(&format!(".ssh/conf.d/{i}.conf"), format!("Host h{i}\n"));
    }
    let path = f.write(".ssh/config", "Include conf.d/*.conf\nHost last\n");
    let with = |limits: Limits| {
        Config::load(&path, &LoadOptions { limits, ..LoadOptions::user(&f.0) })
            .map(|c| (c.has_errors(), c.declared().iter().filter(|d| d.name.starts_with('h')).count()))
    };
    assert_eq!(with(Limits::default()).unwrap(), (false, 5));
    assert_eq!(with(Limits { folder_entries: 3, ..Limits::default() }).unwrap(), (true, 0));
    assert_eq!(with(Limits { names: 3, ..Limits::default() }).unwrap(), (true, 0));
    assert!(with(Limits { total_bytes: 1, ..Limits::default() }).is_err());
}

#[test]
fn a_source_keeps_names_apart_and_finds_the_declaration_that_applies() {
    let f = Folder::new("names");
    f.write(".ssh/off.conf", "Host build\n HostName wrong.example\n");
    f.write(
        ".ssh/config",
        "Match originalhost nobody\n Include off.conf\nHost build\n HostName right.example\n\
         Host Build\n HostName upper.example\n",
    );
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    let build = source.host("build").unwrap();
    assert_eq!((build.effective.hostname(), build.line), ("right.example", 3));
    assert_eq!(source.host("Build").unwrap().effective.hostname(), "upper.example");
    // A mark changes what is offered, so it is a change; a moved line is not.
    f.write(".ssh/config", "# a note\n\nHost build\n HostName right.example\n");
    assert!(source.refresh().modified.is_empty());
    f.write(".ssh/config", "Host build # shellglow:ignore\n HostName right.example\n");
    assert_eq!(source.refresh().modified, ["build"]);
}

#[test]
fn a_refused_reading_is_not_tried_again_and_recovery_is_told() {
    let f = Folder::new("recovery");
    f.write(".ssh/config", "Host a\n Port 2222\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    f.write(".ssh/config", "Host a\n Port 70000\n");
    assert!(source.changed_on_disk());
    assert!(source.refresh().kept_previous);
    assert_eq!(source.host("a").unwrap().effective.port(), 2222);
    assert!(!source.changed_on_disk(), "the same refused files would be read forever");
    f.write(".ssh/config", "Host a\n Port 2222\n");
    let back = source.refresh();
    assert!(back.recovered && back.is_empty() && back.error.is_none());
    assert!(!source.refresh().recovered);
}

#[test]
fn a_first_reading_openssh_would_refuse_is_not_used() {
    let f = Folder::new("first");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    assert!(source.refresh().error.is_some());
    f.write(".ssh/config", "Host a\n Port 70000\n");
    let changes = source.refresh();
    assert!(changes.error.is_some() && !changes.recovered && !changes.kept_previous, "{changes:?}");
    assert!(source.hosts().is_empty() && !source.status().loaded && source.status().errors == 1);
    f.write(".ssh/config", "Host a\n Port 7000\n");
    assert!(source.refresh().recovered);
    // A new problem alone is told, and so is its end.
    f.write(".ssh/config", "Include ~other/config\nHost a\n Port 7000\n");
    let changes = source.refresh();
    assert!(changes.is_empty() && changes.diagnostics_changed && changes.diagnostics.len() == 1);
    assert!(!source.refresh().diagnostics_changed);
    f.write(".ssh/config", "Host a\n Port 7000\n");
    assert!(source.refresh().diagnostics_changed);
}

#[test]
fn an_inventory_too_large_to_look_up_is_refused_quickly() {
    let f = Folder::new("large");
    let hosts = |n: usize| (0..n).map(|i| format!("Host h{i}\n")).collect::<String>();
    f.write(".ssh/config", hosts(60_000));
    let started = std::time::Instant::now();
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    assert!(source.refresh().error.is_some_and(|e| e.contains("too many hosts")));
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    f.write(".ssh/config", hosts(1000));
    assert_eq!(source.refresh().added.len(), 1000);
}

#[test]
fn what_an_include_would_read_is_noticed_once_it_is_there() {
    let f = Folder::new("later");
    f.write(".ssh/teams/one/note", "");
    f.write(".ssh/config", "Include teams/*/ssh/*.conf\nInclude more/extra.conf\nHost a\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    assert!(!source.changed_on_disk());
    f.write(".ssh/teams/one/ssh/new.conf", "Host b\n");
    assert!(source.changed_on_disk());
    assert_eq!(source.refresh().added, ["b"]);
    assert!(!source.changed_on_disk());
    f.write(".ssh/more/extra.conf", "Host c\n");
    assert!(source.changed_on_disk());
    assert_eq!(source.refresh().added, ["c"]);
}

#[cfg(unix)]
#[test]
fn a_link_whose_target_is_made_later_and_rights_given_back_are_noticed() {
    use std::os::unix::fs::PermissionsExt;
    let f = Folder::new("repair");
    std::os::unix::fs::symlink(f.0.join(".ssh/real.conf"), f.0.join(".ssh/link.conf")).unwrap();
    let path = f.write(".ssh/config", "Include link.conf\nHost a\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    f.write(".ssh/real.conf", "Host b\n");
    assert!(source.changed_on_disk());
    assert_eq!(source.refresh().added, ["b"]);
    let mode = |m| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(m)).unwrap();
    f.write(".ssh/config", "Host c\n");
    mode(0o000);
    if std::fs::File::open(&path).is_ok() {
        return; // root reads everything
    }
    assert!(source.refresh().kept_previous);
    assert!(!source.changed_on_disk());
    mode(0o600);
    assert!(source.changed_on_disk());
    assert_eq!(source.refresh().added, ["c"]);
}

#[test]
fn a_byte_order_mark_counts_towards_the_total() {
    let f = Folder::new("bom");
    f.write(".ssh/a", "Host b\n");
    let limits = Limits { total_bytes: 17, ..Limits::default() };
    let errors = |text: &str| {
        let path = f.write(".ssh/config", text);
        Config::load(&path, &LoadOptions { limits, ..LoadOptions::user(&f.0) }).unwrap().has_errors()
    };
    assert!(!errors("Include a\n"));
    assert!(errors("\u{feff}Include a\n"));
}

#[test]
fn an_exported_path_means_the_same_under_the_exported_name() {
    let text = "Host A\n HostName 1.example\n IdentityFile /keys/%n\n\
                Host a\n HostName 2.example\n IdentityFile /keys/%n\n\
                Host j\n HostName 3.example\n ProxyJump A\n IdentityFile /keys/%j\n";
    let found = import_ssh_config_from(&Config::parse_text(text, "config"), &cx(Path::new("/h")));
    let bundle = Bundle { hosts: found.hosts, keys: found.keys, ..Bundle::default() };
    let out = export_ssh_config_with_notes(&bundle).text;
    for line in ["Host a-2\n", "IdentityFile /keys/%n\n", "IdentityFile /keys/a\n", "IdentityFile /keys/A\n"]
    {
        assert!(out.contains(line), "{line}{out}");
    }
    assert!(!out.contains("%j"), "{out}");
}

#[test]
fn sharing_without_usernames_drops_the_name_from_the_configuration() {
    let text = "Host joe@web\n HostName web\n User joe\n";
    let found = import_ssh_config_from(&Config::parse_text(text, "config"), &cx(Path::new("/h")));
    let mut bundle = Bundle { hosts: found.hosts, ..Bundle::default() };
    assert!(bundle.hosts[0].extra.contains_key(FROM_NAME));
    bundle.strip_personal(shellglow_core::export::Strip { secrets: true, usernames: true });
    assert!(!format!("{:?}", bundle.hosts[0].extra).contains("joe"), "{:?}", bundle.hosts[0]);
}

#[test]
fn an_imported_host_from_an_included_file_is_present_not_a_clash() {
    let f = Folder::new("included");
    f.write(".ssh/conf.d/team.conf", "Host team\n HostName team.example\n");
    f.write(".ssh/config", "Include conf.d/*.conf\n");
    let found = import_ssh_config_from(&f.load().unwrap(), &cx(&f.0));
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    source.refresh();
    let r = source.reconcile(&found.hosts);
    assert_eq!((r.present.len(), r.new.len(), r.clashes.len()), (1, 0, 0), "{r:?}");
    f.write(".ssh/config", "Host other\n");
    source.refresh();
    assert_eq!(source.reconcile(&found.hosts).orphaned.len(), 1);
}

#[test]
fn an_import_fills_in_key_paths_and_keeps_no_key_itself() {
    let text = "Host a\n HostName a.example\n User alice\n IdentityFile ~/.ssh/%r\n IdentityFile ~/.ssh/second\n \
                IdentityFile \"-----BEGIN OPENSSH PRIVATE KEY----- c2VjcmV0\"\n IPQoS lowdelay\n \
                LocalCommand /home/alice/run\n\
                Host build # shellglow:ignore\nHost build\n HostName b.example\n";
    let home = Path::new("/home/alice");
    let found = import_ssh_config_from(&Config::parse_text(text, "config"), &cx(home));
    assert_eq!(found.keys[0].path.as_deref(), Some("/home/alice/.ssh/alice"));
    assert_eq!(found.hosts.len(), 2, "a marked block hides only itself");
    // Written back as it was, until the host gets another key or user.
    let mut bundle = Bundle { hosts: found.hosts.clone(), keys: found.keys.clone(), ..Bundle::default() };
    assert!(export_ssh_config_with_notes(&bundle).text.contains("IdentityFile ~/.ssh/%r\n"));
    bundle.hosts[0].options.username = Some("bob".into());
    assert!(export_ssh_config_with_notes(&bundle).text.contains("IdentityFile /home/alice/.ssh/alice\n"));
    bundle.hosts[0].options.username = Some("alice".into());
    bundle.keys[0].path = Some("/keys/other".into());
    let text = export_ssh_config_with_notes(&bundle).text;
    assert!(text.contains("IdentityFile /keys/other\n") && !text.contains("%r"), "{text}");
    let kept = format!("{:?}", found.hosts[0].extra);
    assert!(kept.contains("second") && !kept.contains("c2VjcmV0"), "{kept}");
    assert!(found.warnings.iter().any(|w| w.contains("private key")), "{:?}", found.warnings);

    // Shared without secrets: no key files, programs or source paths; the rest stays.
    let mut bundle = Bundle { hosts: found.hosts.clone(), ..Bundle::default() };
    bundle.strip_personal(shellglow_core::export::Strip { secrets: true, usernames: false });
    let shared = format!("{:?}", bundle.hosts[0].extra);
    assert!(shared.contains("IPQoS"), "{shared}");
    for gone in ["second", "LocalCommand", "ssh_config.source", "ssh_config.root", "ssh_config.written"] {
        assert!(!shared.contains(gone), "{gone}: {shared}");
    }

    // A host that is already here gains what was kept.
    let here = Host { label: "a".into(), address: "a.example".into(), ..found.hosts[0].clone() };
    let mut all = Bundle { hosts: vec![Host { extra: Default::default(), ..here }], ..Bundle::default() };
    shellglow_core::import::merge(&mut all, found);
    assert!(all.hosts[0].extra.get(PRESERVED).is_some_and(|p| p.contains("IPQoS")), "{:?}", all.hosts[0]);
}

#[test]
fn every_program_an_import_would_run_is_named_first() {
    // More other warnings than are kept.
    let mut text = "Bogus\n".repeat(600);
    for i in 0..600 {
        text += &format!("Host h{i}\n HostName h{i}.example\n ForwardAgent yes\n ProxyCommand run-{i} %h\n");
    }
    let found = shellglow_core::import::vet(import_ssh_config_from(
        &Config::parse_text(&text, "c"),
        &cx(Path::new("/h")),
    ));
    assert_eq!(found.hosts.len(), 600);
    for i in 0..600 {
        assert!(found.warnings[i].contains(&format!("run-{i} ")), "{}", found.warnings[i]);
    }
}

#[test]
fn nested_alias_refresh_keeps_the_last_good_negation_and_precedence_together() {
    let f = Folder::new("alias-refresh");
    f.write(".ssh/config", "Include team.conf\nHost *\n User fallback\n");
    f.write(".ssh/team.conf", "Include details.conf\nHost team-* !team-backup\n User team\n");
    f.write(".ssh/details.conf", "Host team-db\n User database\n");
    let mut source = LocalSource::user(&f.0, cx(&f.0));
    let check = |source: &LocalSource, db: &str| {
        for (alias, user) in [("team-db", db), ("team-web", "team"), ("team-backup", "fallback")] {
            assert_eq!(source.resolve(&Request::host(alias)).unwrap().user(), Some(user), "{alias}");
        }
    };
    source.refresh();
    check(&source, "database");
    f.write(".ssh/details.conf", "Host team-db\n User \"partial\n");
    assert!(source.refresh().kept_previous);
    check(&source, "database");
    f.write(".ssh/details.conf", "Host team-db\n User recovered\n");
    assert!(!source.refresh().kept_previous);
    check(&source, "recovered");
}
