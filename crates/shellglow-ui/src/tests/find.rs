// SPDX-License-Identifier: GPL-3.0-only
//! What was hard to come by: tools and actions by name in the palette, the local SSH server's key, and the way
//! to a vault when a password needs one.

use super::{FeaturesOff, World, labelled, press, world, world_with};
use shellglow_core::secret::Secret;
use shellglow_policy::{Layer, Policy, RawValue, Source};
use slint::{ComponentHandle, Model};
use std::sync::Arc;
use std::time::Duration;

/// What the palette finds first for some words: its id, and what it says beside it.
fn first(w: &World, text: &str) -> (String, String) {
    w.ui.palette_search("");
    w.ui.palette_search(text);
    let row = w.ui.api().get_palette().row_data(0).unwrap();
    (row.id.into(), row.detail.into())
}
fn run(w: &World, text: &str, id: &str) {
    assert_eq!(first(w, text).0, id, "{text}");
    w.ui.palette_run(0);
}
fn last(w: &World) -> String {
    w.ui.api().get_toasts().iter().last().map(|t| t.text.to_string()).unwrap_or_default()
}
/// A terminal in front that says nothing.
fn terminal(w: &World) -> Arc<shellglow_core::live::Live> {
    let _in = w._rt.enter();
    let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
    let s = w.ui.core.open_link("t", link, (60, 5));
    w.ui.show_session(&s);
    s
}

#[test]
fn every_tool_is_found_by_its_name_in_every_language() {
    let w = world();
    for lang in ["en", "pt-PT", "de", "fr", "es"] {
        w.ui.set_setting("ui.language", lang);
        let tools: Vec<_> = w.ui.app.global::<crate::Tools>().get_list().iter().collect();
        assert_eq!(tools.len(), crate::help::TOOLS.len());
        for (i, t) in tools.iter().enumerate() {
            w.ui.go("hosts");
            run(&w, &t.name, &format!("tool:{}", t.id));
            assert_eq!(
                (w.ui.api().get_page().as_str(), w.ui.api().get_tool_at()),
                ("tools", i as i32),
                "{lang}"
            );
        }
    }
    w.ui.set_setting("ui.language", "en");
    // The words the issue tried, and what people call them elsewhere.
    assert!(first(&w, "compare").0.starts_with("tool:"));
    for (word, id) in [("nslookup", "tool:dns"), ("grep", "tool:search"), ("cidr", "tool:subnet")] {
        assert_eq!(first(&w, word).0, id);
    }
}

#[test]
fn common_actions_are_found_and_done() {
    let w = world();
    let a = w.ui.api();
    for (word, id) in [
        ("help", "do:help"),
        ("lock", "do:lock"),
        ("lock shellglow", "do:lock"),
        ("export hosts", "do:export-hosts"),
        ("files on", "do:files-on-host"),
        ("record output", "do:record"),
        ("broadcast", "do:broadcast"),
        ("stop ai", "do:stop-ai"),
    ] {
        assert_eq!(first(&w, word).0, id, "{word}");
    }
    // Without a terminal, what needs one says so.
    for word in ["record output", "broadcast"] {
        run(&w, word, if word == "broadcast" { "do:broadcast" } else { "do:record" });
        assert_eq!(last(&w), "Open a terminal first");
    }
    assert!(!a.get_broadcast());
    run(&w, "files on", "do:files-on-host");
    assert_eq!(a.get_page(), "files");
    let s = terminal(&w);
    w.ui.go("hosts");
    run(&w, "broadcast", "do:broadcast");
    assert!(a.get_broadcast() && a.get_page() == "terminal");
    run(&w, "broadcast", "do:broadcast");
    assert!(!a.get_broadcast());
    run(&w, "record output", "do:record");
    assert!(s.recording());
    assert_eq!(first(&w, "record output").1, "Recording this session");
    run(&w, "record output", "do:record");
    assert!(!s.recording());
    // AI access goes off whatever was on.
    w.ui.core.set_ai(true).unwrap();
    run(&w, "stop ai", "do:stop-ai");
    assert!(!w.ui.core.settings.bool("ai_access.enabled"));
    assert_eq!(first(&w, "stop ai").1, w.ui.say("ai-off", "", ""));
}

struct Held;
impl Source for Held {
    fn read(&self, layer: Layer) -> std::collections::BTreeMap<String, RawValue> {
        if layer != Layer::MachineManaged {
            return Default::default();
        }
        ["sharing.enabled", "tools.port_scanner", "terminal.log_output"]
            .into_iter()
            .map(|k| (k.to_string(), RawValue::Dword(0)))
            .collect()
    }
}

#[test]
fn what_the_organisation_turned_off_says_so_in_the_palette_and_does_nothing() {
    let w = world_with(Policy::load(&Held));
    let off = |feature: &str| w.ui.say("turned-off", feature, "");
    let s = terminal(&w);
    w.ui.go("hosts");
    for (word, id, feature) in [
        ("port scan", "tool:ports", "tool"),
        ("export hosts", "do:export-hosts", "exports"),
        ("record output", "do:record", "recording"),
    ] {
        assert_eq!(first(&w, word), (id.to_string(), off(feature)));
        w.ui.palette_run(0);
        assert_eq!(last(&w), off(feature));
    }
    assert!(!s.recording() && w.ui.api().get_page() != "tools");
    assert!(w.ui.api().get_record_locked());
    // A tool nobody turned off still opens.
    run(&w, "whois", "tool:whois");
    let w = std::thread::spawn(|| {
        let w = world_with(Policy::load(&FeaturesOff));
        first(&w, "files on").1
    });
    assert_eq!(w.join().unwrap(), off("sftp"));
}

#[test]
fn the_ssh_server_shows_its_key_s_fingerprint_while_it_runs() {
    let w = world();
    let _in = w._rt.enter();
    let a = w.ui.api();
    w.ui.app.window().set_size(slint::LogicalSize::new(1200.0, 1600.0));
    w.ui.go("servers");
    w.ui.server_enable("SSH", true);
    let at = a.get_servers().iter().position(|s| s.id == "SSH").unwrap();
    a.set_server_at(at as i32);
    let shown = || a.get_servers().row_data(at).unwrap();
    assert_eq!(shown().fingerprint, "");
    let folder = std::env::temp_dir().join(shellglow_core::model::new_id());
    std::fs::create_dir_all(&folder).unwrap();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut f = a.get_server_form();
    f.folder = folder.to_string_lossy().into_owned().into();
    f.password = "made up for this test".into();
    f.port = free.to_string().into();
    a.set_server_form(f);
    w.ui.server_toggle("SSH");
    for _ in 0..1000 {
        w.ui.refresh_servers();
        if shown().running {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(shown().fingerprint.starts_with("SHA256:"), "{:?}", shown());
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert!(!labelled(&w.ui, &shown().fingerprint).is_empty());
    press(&w.ui, "Copy fingerprint");
    // Only while it runs.
    w.ui.server_toggle("SSH");
    for _ in 0..1000 {
        w.ui.refresh_servers();
        if !shown().running {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!((shown().running, shown().fingerprint.as_str()), (false, ""));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_password_without_a_vault_is_kept_in_the_form_and_a_vault_is_offered() {
    let w = world();
    let a = w.ui.api();
    w.ui.new_host(0);
    let mut f = a.get_form();
    f.address = "box.example".into();
    f.password = "made up".into();
    a.set_form(f);
    w.ui.save_form();
    let toast = a.get_toasts().iter().last().unwrap();
    assert_eq!(
        (toast.text.as_str(), toast.action.as_str()),
        (
            "Passwords are kept in the vault, and there isn't one yet. Choose a master password, then try again.",
            "Set up"
        )
    );
    assert!(a.get_sheet_open() && w.ui.core.hosts().is_empty());
    assert_eq!(a.get_form().password, "made up");
    // Its button asks for a master password over the editor, which keeps what was typed.
    w.ui.toast_action(toast.id);
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), w.ui.say("vault-new", "", ""));
    w.ui.prompt_done(false);
    assert!(a.get_sheet_open() && a.get_form().password == "made up");
    // Once there is one, the password is kept and the host only says where.
    w.ui.core.create_vault(&Secret::new("a long made up password")).unwrap();
    w.ui.save_form();
    for _ in 0..500 {
        if !w.ui.core.hosts().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(w.ui.core.hosts().first().unwrap().options.password.is_some());
}
