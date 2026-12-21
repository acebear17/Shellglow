// SPDX-License-Identifier: GPL-3.0-only
//! Made-up hosts and a recorded session, for pictures of the program. Nothing here is real.

use crate::ui::Ui;
use shellglow_core::model::{Group, Host, Options, Protocol, Snippet};
use shellglow_core::session::replay;
use slint::ComponentHandle;
use std::rc::Rc;

const TEXT: &str = "\x1b[38;5;215m●\x1b[0m Welcome to \x1b[1mharbour-web-1\x1b[0m\r\n  Debian 13, 4 cores, 8 GB\r\n\r\n\x1b[32mana@harbour-web-1\x1b[0m:\x1b[34m~\x1b[0m$ systemctl status caddy --no-pager\r\n\x1b[32m●\x1b[0m caddy.service - Web server\r\n     Loaded: loaded (/usr/lib/systemd/system/caddy.service; enabled)\r\n     Active: \x1b[32mactive (running)\x1b[0m since Tue 2026-12-01 08:12:44 UTC; 1 day 3h ago\r\n   Main PID: 812 (caddy)\r\n     Memory: 41.2M (peak: 58.9M)\r\n        CPU: 1min 12.408s\r\n\r\nDec 02 11:02:19 harbour-web-1 caddy[812]: INFO served 10.20.0.14 in 2 ms\r\nDec 02 11:02:21 harbour-web-1 caddy[812]: WARNING slow upstream 10.20.0.31:8080\r\nDec 02 11:02:24 harbour-web-1 caddy[812]: ERROR upstream 10.20.0.31:8080 timed out\r\n\x1b[32mana@harbour-web-1\x1b[0m:\x1b[34m~\x1b[0m$ df -h /\r\nFilesystem      Size  Used Avail Use% Mounted on\r\n/dev/sda1        79G   16G   60G  21% /\r\n\x1b[32mana@harbour-web-1\x1b[0m:\x1b[34m~\x1b[0m$ ";

const OTHER: &str = "\x1b[32mana@harbour-db-1\x1b[0m:\x1b[34m/srv/data\x1b[0m$ ls --color\r\n\x1b[34mbackups\x1b[0m   \x1b[34mdumps\x1b[0m   \x1b[32mrotate.sh\x1b[0m   schema.sql   notes.md\r\n\x1b[32mana@harbour-db-1\x1b[0m:\x1b[34m/srv/data\x1b[0m$ git log --oneline -4\r\n\x1b[33m9f2c1ab\x1b[0m Rotate dumps weekly\r\n\x1b[33m4b81d02\x1b[0m Add restore notes\r\n\x1b[33me07aa51\x1b[0m Tighten access\r\n\x1b[33m01c9de4\x1b[0m First import\r\n\x1b[32mana@harbour-db-1\x1b[0m:\x1b[34m/srv/data\x1b[0m$ ";

const SAMPLE: &str = "[Bookmarks]\nSubRep=\nImgNum=42\nharbour-mail=#109#0%10.20.0.40%22%ana%%-1%-1%%%%%0%-1%0%%%-1%-1%0%0%%1080%%0%0%1%#x#0# #-1\nharbour-web-2=#109#0%10.20.0.12%22%ana%%-1%-1%%%%%0%-1%0%%%-1%-1%0%0%%1080%%0%0%1%#x#0# #-1\nlinux=#151#14%Ubuntu%\n[Passwords]\nssh22:ana@10.20.0.40=x\n";

/// The Snippets page with many hosts: choosing them, looking a run over, or following one. The hosts
/// are all this computer: one port refuses, so some fail, and one listens and says nothing, so some are
/// still connecting.
fn many_hosts(ui: &Rc<Ui>, page: &str) {
    let s = &ui.core.store;
    // Kept open until the program ends with its picture.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").ok();
    let port = silent.as_ref().and_then(|l| l.local_addr().ok()).map_or(1, |a| a.port());
    std::mem::forget(silent);
    let group = s
        .put(&Group { name: "Application servers in the Lisbon data centre".into(), ..Group::default() })
        .ok();
    let mut chosen = Vec::new();
    for i in 1..=40 {
        let label = if i == 3 {
            "harbour-app-3, the one with an uncommonly long name that has to be cut short".to_string()
        } else {
            format!("harbour-app-{i}")
        };
        let h = Host {
            label,
            address: "127.0.0.1".into(),
            protocol: Protocol::Ssh,
            group: group.clone().filter(|_| i % 2 == 0),
            options: Options {
                username: Some("ana".into()),
                port: Some(if i % 3 == 0 { port } else { 1 }),
                ..Options::default()
            },
            ..Host::default()
        };
        if let Ok(id) = s.put(&h) {
            chosen.push(id);
        }
    }
    let snippet = Snippet {
        label: "Clear the package cache and show what is left on each disk".into(),
        script: "sudo rm -rf /var/cache/apt/archives/*.deb\ndf -h\njournalctl --disk-usage".into(),
        ..Snippet::default()
    };
    let snippet = s.put(&snippet).unwrap_or_default();
    ui.refresh_hosts();
    ui.go("snippets");
    for id in &chosen {
        ui.target_toggle(id);
    }
    match page {
        "snippets-pick" => {
            ui.api().set_target_search("app-1".into());
            ui.refresh_targets();
        }
        "snippets-none" => {
            ui.api().set_target_search("no such host".into());
            ui.refresh_targets();
        }
        "snippets-review" => ui.snippet_run(&snippet),
        _ => {
            ui.snippet_run(&snippet);
            ui.run_confirm();
            // Stopped once some have failed and others are still at it.
            if page == "snippets-stopped" {
                let ui = ui.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(700), move || ui.run_stop());
            }
        }
    }
}

pub fn fill(ui: &Rc<Ui>) {
    let page = std::env::var("SHELLGLOW_DEMO_PAGE").unwrap_or_default();
    if crate::showcase::is_showcase(&page) {
        crate::showcase::stage(ui, &page);
        return looks(ui);
    }
    let s = &ui.core.store;
    let g = |name: &str| s.put(&Group { name: name.into(), ..Group::default() }).unwrap_or_default();
    let (prod, _lab) = (g("Production"), g("Lab"));
    let host =
        |label: &str, address: &str, p: Protocol, group: Option<&String>, tags: &[&str], tone: &str| {
            let h = Host {
                label: label.into(),
                address: address.into(),
                protocol: p,
                group: group.cloned(),
                tags: tags.iter().map(|t| (*t).to_string()).collect(),
                color: tone.into(),
                favorite: tone == "amber",
                options: Options { username: Some("ana".into()), ..Options::default() },
                ..Host::default()
            };
            let _ = s.put(&h);
        };
    host("harbour-web-1", "10.20.0.11", Protocol::Ssh, Some(&prod), &["web", "eu"], "amber");
    host("harbour-web-2", "10.20.0.12", Protocol::Ssh, None, &["web"], "");
    host("harbour-db-1", "10.20.0.31", Protocol::Ssh, None, &["db"], "teal");
    host("lighthouse", "192.0.2.10", Protocol::Ssh, None, &[], "amber");
    host("switch-a", "10.20.0.2", Protocol::Telnet, None, &["net"], "grey");
    host("backups", "", Protocol::S3, None, &[], "");
    host("console", "COM3", Protocol::Serial, None, &[], "");
    host("desk", "10.20.0.50", Protocol::Vnc, None, &[], "");
    let snippet = Snippet {
        label: "Restart service".into(),
        script: "sudo systemctl restart {{service}}".into(),
        ..Snippet::default()
    };
    let _ = s.put(&snippet);
    let a = ui.core.open_link(
        "harbour-web-1",
        replay(vec![(0, TEXT.into()), (9_000_000, Vec::new())]),
        (100, 30),
    );
    let b = ui.core.open_link(
        "harbour-db-1",
        replay(vec![(0, OTHER.into()), (9_000_000, Vec::new())]),
        (100, 30),
    );
    ui.show_session(&b);
    ui.show_session(&a);
    ui.demo_join(&b.id);
    ui.refresh_hosts();
    looks(ui);
    // Which page to picture, for checking every screen.
    let page = std::env::var("SHELLGLOW_DEMO_PAGE").unwrap_or_default();
    pages(ui, &page);
}

/// The look, the language and the size of the window the picture is taken of.
fn looks(ui: &Rc<Ui>) {
    // The look and the language come first, so the page is drawn and worded in them.
    for (k, v) in [
        ("ui.theme", "SHELLGLOW_DEMO_LOOK"),
        ("ui.language", "SHELLGLOW_DEMO_LANGUAGE"),
        ("ui.accent", "SHELLGLOW_DEMO_ACCENT"),
    ] {
        if let Ok(v) = std::env::var(v) {
            ui.set_setting(k, &v);
        }
    }
    // The size of the window, as "1280x720".
    if let Ok(size) = std::env::var("SHELLGLOW_DEMO_SIZE")
        && let Some((w, h)) = size.split_once('x')
        && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
    {
        ui.app.window().set_size(slint::LogicalSize::new(w, h));
    }
}

/// The Scripts page, a script's tab, and what a run asks. The scripts are the ones that come with Shellglow, the
/// hosts are made up, and nothing connects anywhere: the run that would is shown only up to its question.
fn scripts(ui: &Rc<Ui>, page: &str) {
    ui.go("scripts");
    let page = page.to_string();
    let later = |after: u64, then: fn(&Rc<Ui>)| {
        slint::Timer::single_shot(std::time::Duration::from_millis(after), move || crate::ui::with_ui(then));
    };
    // Once the library is listed.
    later(
        400,
        match page.as_str() {
            "scripts-new" => |ui| ui.script_do("new", ""),
            "script-open" => |ui| ui.script_do("open", "builtin:hello-world"),
            "script-run" => |ui| ui.script_do("run", "builtin:hello-world"),
            // The same run in the worker program beside Shellglow, shut in by the system.
            "script-contained" => |ui| {
                ui.set_setting("scripts.require_process_isolation", "true");
                ui.script_do("run", "builtin:hello-world");
            },
            "script-values" => |ui| ui.script_do("run", "builtin:parameters"),
            "script-allow" => |ui| ui.script_do("run", "builtin:uptime"),
            _ => |_| {},
        },
    );
    if page == "script-allow" {
        // Its hosts are asked for first: two are ticked, and then it asks whether it may.
        later(1000, |ui| {
            for host in ui.core.hosts().into_iter().take(2) {
                ui.target_toggle(&host.id);
            }
            ui.script_form_answer(1);
        });
    }
}

fn pages(ui: &Rc<Ui>, page: &str) {
    match page {
        "" => {}
        "sheet" => {
            ui.go("hosts");
            if let Some(h) = ui.core.hosts().into_iter().next() {
                ui.edit_host(&h.id);
            }
        }
        "serial" | "wsl" => {
            ui.go("hosts");
            if let Some(h) = ui.core.hosts().into_iter().find(|h| h.label == "console") {
                ui.edit_host(&h.id);
            }
        }
        "managers" => ui.open_settings("managers"),
        "about" => ui.open_settings("about"),
        "terminal-settings" => ui.open_settings("Terminal"),
        "logs" => ui.open_settings("Logs"),
        "highlighting" => ui.open_settings(crate::nav::HIGHLIGHTING),
        "documents-settings" => ui.open_settings("Documents"),
        "highlighting-rule" => {
            ui.open_settings(crate::nav::HIGHLIGHTING);
            ui.highlight_rule_pick(0);
        }
        "update" => {
            ui.core.update_example();
            ui.update_show();
            // Pictures never look online, so the title bar is told by hand.
            ui.api().set_update_pill(true);
        }
        "update-ready" => {
            ui.core.update_example();
            ui.update_show();
            // Downloaded and checked, with sessions open: what the window asks.
            ui.api().set_update_step(7);
        }
        "logs-off" => {
            ui.set_setting("logs.space_mb", "0");
            ui.open_settings("Logs");
        }
        "server" | "compare" | "subnet" => {
            ui.go(if page == "server" { "servers" } else { "tools" });
            match page {
                "server" => {
                    ui.server_enable("DHCP", true);
                    ui.api().set_server_at(7);
                }
                "compare" => ui.api().set_tool_at(12),
                _ => ui.api().set_tool_at(7),
            }
        }
        "dock" => ui.toggle_dock(),
        "scripts" | "scripts-new" | "script-open" | "script-run" | "script-contained" | "script-values"
        | "script-allow" => {
            scripts(ui, page);
        }
        "scripts-settings" => ui.open_settings("Scripting"),
        "tip" => {
            slint::Timer::single_shot(std::time::Duration::from_millis(300), || {
                crate::ui::with_ui(|ui| {
                    let position = slint::LogicalPosition::new(324.0, 63.0);
                    ui.app.window().dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
                });
            });
        }
        "new-tab" => ui.new_tab(),
        "meters" => {
            slint::Timer::single_shot(std::time::Duration::from_millis(500), || {
                crate::ui::with_ui(|ui| {
                    let row = |text: &str, value, system: &str| crate::MeterRow {
                        text: text.into(),
                        level: 0,
                        value,
                        system: system.into(),
                    };
                    let a = ui.api();
                    a.set_meter_note("".into());
                    a.set_meters_shown(true);
                    let system = std::env::var("SHELLGLOW_DEMO_SYSTEM").unwrap_or_else(|_| "debian".into());
                    a.set_meters(crate::ui::model(vec![
                        row("harbour-web-1", -1.0, &system),
                        row("CPU 1%", 0.01, ""),
                        row("RAM 958 MB of 3.8 GB", 0.25, ""),
                        row("In 1.3 KB/s, out 4.9 KB/s", -1.0, ""),
                        row("Up 1 min", -1.0, ""),
                        row("ana (x2)", -1.0, ""),
                        row("/ 14%", 0.14, ""),
                        row("/boot 33%", 0.33, ""),
                    ]));
                });
            });
        }
        "sign-in" => {
            slint::Timer::single_shot(std::time::Duration::from_millis(600), || {
                crate::ui::with_ui(|ui| {
                    let a = ui.api();
                    a.set_ask_name("ana".into());
                    a.set_ask_can_save(true);
                    let field = |label: &str, secret, text: &str| crate::AskField {
                        label: label.into(),
                        secret,
                        text: text.into(),
                    };
                    a.set_ask(crate::AskData {
                        kind: 2,
                        title: ui.say("sign-in", "harbour-web-1", "").into(),
                        fields: crate::ui::model(vec![
                            field("Username", false, "ana"),
                            field("Password", true, ""),
                        ]),
                        ..crate::AskData::default()
                    });
                    a.set_asking(true);
                })
            });
        }
        "import" => {
            ui.go("hosts");
            ui.import_open();
        }
        "import-how" => {
            ui.go("hosts");
            ui.import_open();
            ui.import_pick("mxt");
        }
        "import-show" => {
            ui.go("hosts");
            ui.import_open();
            ui.import_pick("mxt");
            let sample = shellglow_core::import::import_mxtsessions(SAMPLE.as_bytes());
            if let Ok(p) = ui.core.preview(sample) {
                ui.import_show(p);
            }
        }
        "own-window" => {
            let id = ui.state.borrow().tabs.first().map(|t| t.id.clone());
            slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
                crate::ui::with_ui(|ui| ui.detach_tab(&id.unwrap_or_default(), None));
            });
        }
        "palette" => {
            ui.api().set_palette_open(true);
            ui.palette_search("");
        }
        "paste" => {
            if let Some(id) = ui.active() {
                ui.paste(
                    &id,
                    "cd /srv/data\nrm -f dumps/old.sql\nsudo systemctl restart caddy\ngit status\necho \"all done\"\n".into(),
                );
            }
        }
        "snippets-pick" | "snippets-none" | "snippets-review" | "snippets-run" | "snippets-stopped" => {
            many_hosts(ui, page);
        }
        // Three panes of different sizes.
        "panes" => {
            let c = ui.core.open_link(
                "harbour-web-2",
                replay(vec![(0, OTHER.into()), (9_000_000, Vec::new())]),
                (100, 30),
            );
            ui.show_session(&c);
            ui.pick_tab(0);
            ui.demo_join(&c.id);
            ui.pick_pane(&c.id);
            ui.resize_pane(shellglow_core::workspace::Toward::Right);
            ui.grow_pane(1.0);
        }
        "transfers" | "transfers-history" | "transfers-drop" => transfers(ui, page),
        "ai-settings" | "ai-settings-open" | "ai-full" | "ai-now" | "ai-raise" => autonomy(ui, page),
        p => ui.go(p),
    }
}

/// How much AI programs do on their own: Settings › AI access closed and with its parts open, the question
/// before Fully autonomous, and the AI access page with something going on and with the question about
/// raising a profile. A made-up program on the made-up hosts.
fn autonomy(ui: &Rc<Ui>, page: &str) {
    use shellglow_core::access::{Autonomy, Grant, Mode, Scope, Tool};
    let core = &ui.core;
    let _ = core.set_ai(true);
    let _ = core.connect_program("claude", "Claude");
    let _ = core.set_grants(vec![Grant {
        scope: Scope::All,
        tools: Tool::ALL.into_iter().collect(),
        mode: Mode::AskOnce,
        ..Grant::default()
    }]);
    let _ = core
        .change_setting("ai_access.autonomy", shellglow_policy::Value::Str(Autonomy::Assisted.id().into()));
    ui.dress();
    let host = core.hosts().into_iter().next().map(|h| h.id);
    match page {
        "ai-settings" | "ai-settings-open" | "ai-full" => {
            if page == "ai-settings-open" {
                ui.ai_reveal("ai_access.max_hosts");
                ui.ai_reveal("ai_access.share_terminals");
            }
            ui.open_settings(crate::autonomy::PAGE);
            if page == "ai-full" {
                ui.ai_pick_profile(Autonomy::Full.id());
            }
        }
        "ai-raise" => {
            ui.go("ai");
            ui.raise_ask(None);
        }
        _ => {
            if let Some(host) = &host {
                let _ = core.ai_raise(Some("claude"), host, Autonomy::Semi, 15);
            }
            let _ = core.ai_pause(Some("claude"));
            ui.go("ai");
        }
    }
}

/// The Files page with transfers of this computer in each state: one asking about a file already there, one paused,
/// one that failed and one finished. Made-up files in a folder of their own, gone when the computer cleans it.
fn transfers(ui: &Rc<Ui>, page: &str) {
    use shellglow_core::transfer::queue::{ConflictPolicy, TransferRequest};
    let dir = std::env::temp_dir().join(format!("shellglow-demo-{}", std::process::id()));
    let at = |p: &str| dir.join(p).to_string_lossy().replace('\\', "/");
    for (path, text) in [
        ("releases/report.pdf", "the new report, longer"),
        ("backup/report.pdf", "the old one"),
        ("releases/site.tar", "site"),
        ("releases/logo.png", "logo"),
    ] {
        let file = dir.join(path);
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, text);
    }
    let here = ui.core.local_files();
    let add = |name: &str, policy| {
        ui.core.transfers.add(TransferRequest {
            from: here.clone(),
            from_path: at(&format!("releases/{name}")),
            to: here.clone(),
            to_path: at(&format!("backup/{name}")),
            policy,
            preserve_dates: true,
        })
    };
    add("logo.png", ConflictPolicy::Overwrite);
    add("notes.md", ConflictPolicy::Overwrite);
    let paused = add("site.tar", ConflictPolicy::Overwrite);
    let _ = ui.core.transfers.pause(paused);
    add("report.pdf", ConflictPolicy::Ask);
    ui.go("files");
    for (which, folder) in [(0, "releases"), (1, "backup")] {
        ui.file_go(which, &at(folder));
    }
    let page = page.to_string();
    slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
        crate::ui::with_ui(|ui| {
            ui.refresh_jobs();
            match page.as_str() {
                "transfers-history" => ui.history_show(true),
                "transfers-drop" => {
                    ui.api().set_dropping(true);
                    ui.api().set_drop_side(1);
                }
                _ => {}
            }
        });
    });
}

/// Files for screenshots of the production comparison, document and import actions.
/// The picture mode never takes real inputs or uses the account's vault.
pub struct Examples(std::path::PathBuf);

impl Drop for Examples {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn examples(ui: &Rc<Ui>) -> shellglow_core::Result<Option<Examples>> {
    use shellglow_core::cli::Cli;
    use std::fs;
    let page = std::env::var("SHELLGLOW_DEMO_PAGE").unwrap_or_default();
    if !matches!(
        page.as_str(),
        "compare-files" | "compare-folders" | "edit-file" | "file-bytes" | "ssh-refresh" | "ssh-settings"
    ) {
        return Ok(None);
    }
    let dir = std::env::temp_dir().join(shellglow_core::model::new_id());
    fs::create_dir(&dir)?;
    let guard = Examples(dir.clone());
    if page.starts_with("compare-") {
        let mut a = dir.join("Lisboa");
        let mut b = dir.join("São Paulo");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        fs::write(a.join("site.conf"), "Port 22\nUser ana\n")?;
        fs::write(b.join("site.conf"), "Port 2222\nUser ana\n")?;
        if page == "compare-files" {
            a.push("site.conf");
            b.push("site.conf");
        }
        let cli = Cli::parse([format!("--{page}"), a.display().to_string(), b.display().to_string()])?;
        ui.start_vault(cli.action);
    } else if page == "edit-file" || page == "file-bytes" {
        let file = dir.join("site.conf");
        fs::write(
            &file,
            "# Where the site answers.\nPort 2222\nUser ana\n\n[paths]\nlogs = \"/var/log/site\"\n",
        )?;
        if page == "edit-file" {
            ui.start_vault(Cli::parse(["--edit".to_string(), file.display().to_string()])?.action);
        } else {
            ui.open_document(crate::doc::FileRef::here(&file), crate::doc::Open::Bytes);
        }
    } else {
        let file = dir.join("config");
        fs::write(&file, "Host coast-api\n HostName old.example\nHost archive\n")?;
        ui.core.apply_preview(ui.core.preview_ssh_file(&file)?)?;
        fs::write(
            &file,
            "Host coast-api beacon\n HostName new.example\n Port 2222\n ServerAliveInterval 1m\nHost harbour\n User ana\n",
        )?;
        ui.go("hosts");
        ui.import_open();
        ui.import_pick("shellglow");
        ui.import_show(ui.core.preview_ssh_file(&file)?);
        ui.api().set_inspecting(page == "ssh-settings");
    }
    Ok(Some(guard))
}
