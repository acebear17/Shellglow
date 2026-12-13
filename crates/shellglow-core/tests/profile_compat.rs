// SPDX-License-Identifier: GPL-3.0-only
//! Compatibility at the SQLite boundary. Never derive old input with today's serializers.
// Missing fixture rows and failed setup must fail the test.
#![allow(clippy::unwrap_used)]

use rusqlite::Connection;
use shellglow_core::{
    model::{Group, Host, Macro, MacroStep, Snippet, new_id},
    secret::SecretRef,
    settings::Settings,
    store::Store,
    workspace::{Visit, Workspace},
};
use shellglow_policy::{Layer, Policy, RawValue, Source, Value};
use std::{collections::BTreeMap, path::PathBuf};

struct ProfileFixture(PathBuf);
impl ProfileFixture {
    fn v0_2_0() -> Self {
        let dir = std::env::temp_dir().join(format!("sg-compat-{}", new_id()));
        std::fs::create_dir(&dir).unwrap();
        let profile = Self(dir.join("profile.db"));
        profile.db().execute_batch(include_str!("../../../tests/fixtures/profile-v0.2.0.sql")).unwrap();
        profile
    }
    fn db(&self) -> Connection {
        Connection::open(&self.0).unwrap()
    }
    fn open(&self) -> Store {
        Store::open(&self.0).unwrap()
    }
}
impl Drop for ProfileFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

#[test]
fn v0_2_0_profile_keeps_references_across_repeat_startup_and_rename() {
    let p = ProfileFixture::v0_2_0();
    for label in ["Ação 東京", "Renamed"] {
        let store = p.open();
        let mut h = store.get::<Host>("one").unwrap().unwrap();
        assert_eq!(h.label, label);
        assert!(h.favorite);
        assert_eq!(h.tags, ["produção"]);
        let group = store.get::<Group>(h.group.as_ref().unwrap()).unwrap().unwrap();
        let parent = store.get::<Group>(group.parent.as_ref().unwrap()).unwrap().unwrap();
        assert_eq!(parent.options.port, Some(2222));
        let snippet = store.get::<Snippet>(h.options.startup_snippet.as_ref().unwrap()).unwrap().unwrap();
        assert_eq!(snippet.script, "pwd");
        assert_eq!(snippet.targets, ["one", "two"]);
        for id in snippet.targets {
            assert_eq!(
                store.get::<Host>(&id).unwrap().unwrap().options.password,
                Some(SecretRef::Vault("shared".into()))
            );
        }
        let m = store.get::<Macro>(h.options.startup_macro.as_ref().unwrap()).unwrap().unwrap();
        assert_eq!(m.steps, [MacroStep::Wait { ms: 250 }]);
        assert_eq!(store.get::<Visit>("v").unwrap().unwrap().shell, r"C:\Tools\shell.exe");
        h.label = "Renamed".into();
        assert_eq!(store.put(&h).unwrap(), "one");
    }
}

#[test]
fn previous_workspace_survives_replacement_of_last_and_out_of_order_undo() {
    let p = ProfileFixture::v0_2_0();
    let store = p.open();
    assert!(store.prepare_restore().unwrap());
    store.put(&Workspace { id: "last".into(), ..Default::default() }).unwrap();
    let deleted = store.remove::<Host>(&["one".into(), "two".into()], "bulk").unwrap().unwrap();
    let later = store.remove::<Snippet>(&["setup".into()], "snippet").unwrap().unwrap();
    assert_eq!(store.undo(deleted).unwrap().as_deref(), Some("bulk"));
    assert_eq!(store.all::<Host>().unwrap().len(), 2);
    assert!(store.all::<Snippet>().unwrap().is_empty());
    assert!(store.undo(deleted).unwrap().is_none());
    assert_eq!(store.undo(later).unwrap().as_deref(), Some("snippet"));
    drop(store);
    let store = p.open();
    assert!(!store.prepare_restore().unwrap());
    let saved = store.get::<Workspace>("previous").unwrap().unwrap();
    let tab = saved.tabs.first().unwrap();
    assert!(tab.pinned && !tab.focus_mode);
    let pane = tab.panes.first().unwrap();
    assert!(pane.kind.is_empty() && pane.data.is_empty());
    assert_eq!(tab.layout.panes(), std::slice::from_ref(&pane.id));
    assert_eq!(pane.folder.as_deref(), Some("/srv/ação"));
    assert_eq!(store.get::<Host>(pane.host.as_ref().unwrap()).unwrap().unwrap().label, "Ação 東京");
}

#[test]
fn future_profile_is_refused_without_rewriting_it() {
    let p = ProfileFixture::v0_2_0();
    p.db().execute_batch("PRAGMA user_version=9999").unwrap();
    let original = std::fs::read(&p.0).unwrap();
    for _ in 0..2 {
        let error = Store::open(&p.0).err().unwrap();
        assert!(error.to_string().contains("newer"));
        assert_eq!(std::fs::read(&p.0).unwrap(), original);
    }
}

#[test]
fn interrupted_upgrade_rolls_back_both_settings_and_records() {
    let p = ProfileFixture::v0_2_0();
    {
        let db = p.db();
        db.execute_batch(
            "BEGIN IMMEDIATE; DELETE FROM item; UPDATE setting SET json='false'; PRAGMA user_version=9999;",
        )
        .unwrap();
        // Closing the connection without COMMIT models an abandoned transaction.
    }
    let store = p.open();
    assert_eq!(store.all::<Host>().unwrap().len(), 2);
    let settings = Settings::load(&store, Policy::default()).unwrap();
    assert_eq!(settings.list("keyboard.shortcuts"), ["app.palette=Ctrl+Shift+P"]);
    assert_eq!(settings.int("ssh.keepalive_secs"), 42);
}

struct Restrictions;
impl Source for Restrictions {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        if layer != Layer::MachineManaged {
            return BTreeMap::new();
        }
        BLOCKED.iter().map(|key| ((*key).into(), RawValue::Dword(0))).collect()
    }
}
const BLOCKED: &[&str] = &[
    "transfer.allow_upload",
    "desktop.allow_embedded_rdp",
    "desktop.allow_embedded_vnc",
    "desktop.allow_clipboard",
    "vault.allow_recovery_code",
    "vault.allow_os_unlock",
    "terminal.highlight_export",
    "updates.check",
    "scripts.enabled",
    "ai_access.enabled",
];

#[test]
fn managed_restrictions_survive_restart_without_erasing_personal_preferences() {
    let p = ProfileFixture::v0_2_0();
    let store = p.open();
    for key in BLOCKED {
        store.set_setting(key, &true).unwrap();
    }
    drop(store);
    let store = p.open();
    let settings = Settings::load(&store, Policy::load(&Restrictions)).unwrap();
    for key in BLOCKED {
        assert!(settings.get(key).locked && !settings.bool(key), "{key}");
        assert!(settings.set(key, Value::Bool(true)).is_err(), "{key}");
    }
    let personal = Settings::load(&p.open(), Policy::default()).unwrap();
    for key in BLOCKED {
        assert!(personal.bool(key), "{key}");
    }
}

#[test]
fn changing_preferences_keeps_custom_rules_and_unicode_character_ranges() {
    use shellglow_core::terminal::highlight::profiles::{self, Profile};
    let p = ProfileFixture::v0_2_0();
    let store = p.open();
    let settings = Settings::load(&store, Policy::default()).unwrap();
    let host = store.get::<Host>("one").unwrap().unwrap();
    let id = host.options.highlight.unwrap();
    let mut profile = store.get::<Profile>(&id).unwrap().unwrap();
    assert_eq!(profile.name, "Chamados");
    profile.name = "Tickets".into();
    assert_eq!(profiles::save(&store, &settings, profile).unwrap(), id);
    settings.set(profiles::DEFAULT, Value::Str(id.clone())).unwrap();
    settings.set("terminal.font_size", Value::Int(16)).unwrap();
    drop(settings);
    drop(store);
    let store = p.open();
    let settings = Settings::load(&store, Policy::default()).unwrap();
    assert_eq!(settings.text(profiles::DEFAULT), id);
    let profiles = profiles::own(&store).unwrap();
    let exported = profiles::export(&settings, &profiles).unwrap();
    let imported = profiles::parse(exported.as_bytes()).unwrap();
    assert_eq!(imported, profiles);
    let host = store.get::<Host>("one").unwrap().unwrap();
    assert_eq!(host.options.highlight.as_deref(), Some(id.as_str()));
    let restored = imported.iter().find(|profile| profile.id == id).unwrap();
    assert_eq!(restored.name, "Tickets");
    let (h, errors) = restored.highlighter();
    assert!(errors.is_empty());
    for prefix in ["", "ç", "e\u{301}", "🦀東京", "مرحبا"] {
        let text = format!("{prefix} INC42!");
        let start = prefix.chars().count() + 1;
        let spans = h.spans(&text);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans.first().unwrap().0, start..start + 5);
    }
}

#[test]
fn retrying_a_failed_startup_copy_offers_only_the_matching_snapshot() {
    let p = ProfileFixture::v0_2_0();
    let store = p.open();
    assert!(store.prepare_restore().unwrap());
    let mut last = store.get::<Workspace>("last").unwrap().unwrap();
    last.tabs.first_mut().unwrap().title = "Second launch".into();
    store.put(&last).unwrap();
    let db = p.db();
    db.execute_batch("CREATE TRIGGER blocked BEFORE INSERT ON item WHEN NEW.id='previous' BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(store.prepare_restore().is_err());
    assert_eq!(store.get::<Workspace>("last").unwrap(), Some(last.clone()));
    db.execute_batch("DROP TRIGGER blocked").unwrap();
    drop(store);
    let again = p.open();
    assert!(again.prepare_restore().unwrap());
    assert_eq!(again.get::<Workspace>("previous").unwrap().unwrap().tabs, last.tabs);
}

#[test]
fn a_pending_off_write_cannot_overwrite_a_newer_choice() {
    let p = ProfileFixture::v0_2_0();
    let store = p.open();
    let settings = Settings::load(&store, Policy::default()).unwrap();
    let key = "updates.check";
    settings.set(key, Value::Bool(true)).unwrap();
    let db = p.db();
    db.execute_batch(
        "CREATE TRIGGER blocked BEFORE INSERT ON setting BEGIN SELECT RAISE(ABORT,'full'); END;",
    )
    .unwrap();
    assert!(settings.turn_off(key).is_err());
    assert!(!settings.bool(key));
    db.execute_batch("DROP TRIGGER blocked").unwrap();
    std::thread::scope(|scope| {
        let clone = settings.clone();
        scope.spawn(move || clone.save_off(key).unwrap());
        settings.set(key, Value::Bool(true)).unwrap();
    });
    settings.save_off(key).unwrap();
    assert!(settings.bool(key));
    assert_eq!(p.open().setting::<bool>(key).unwrap(), Some(true));
}

#[test]
fn failed_write_keeps_the_loaded_setting_and_retries_cleanly() {
    let p = ProfileFixture::v0_2_0();
    let store = p.open();
    let settings = Settings::load(&store, Policy::default()).unwrap();
    let db = p.db();
    db.execute_batch("CREATE TRIGGER blocked BEFORE INSERT ON setting BEGIN SELECT RAISE(ABORT,'storage unavailable'); END;").unwrap();
    let key = "ssh.keepalive_secs";
    assert!(settings.set(key, Value::Int(90)).is_err());
    assert_eq!(settings.int(key), 42);
    assert_eq!(store.setting::<i64>(key).unwrap(), Some(42));
    db.execute_batch("DROP TRIGGER blocked").unwrap();
    settings.set(key, Value::Int(90)).unwrap();
    assert_eq!(Settings::load(&p.open(), Policy::default()).unwrap().int(key), 90);
}

#[test]
#[ignore = "extended: large profile bulk edits"]
fn extended_large_profile_round_trip() {
    let p = ProfileFixture::v0_2_0();
    let hosts: Vec<_> = (0..5000)
        .map(|i| Host {
            id: format!("h{i}"),
            address: format!("h{i}.invalid"),
            label: format!("東京 {i}"),
            ..Default::default()
        })
        .collect();
    let ids = p.open().put_all(&hosts, "import").unwrap();
    let store = p.open();
    assert_eq!(store.all::<Host>().unwrap().len(), 5002);
    let change = store.remove::<Host>(&ids, "remove").unwrap().unwrap();
    assert_eq!(store.all::<Host>().unwrap().len(), 2);
    store.undo(change).unwrap().unwrap();
    assert_eq!(p.open().all::<Host>().unwrap().len(), 5002);
}
