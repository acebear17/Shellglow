// SPDX-License-Identifier: GPL-3.0-only
//! The policy crate through its public interface.

// The helpers below are outside #[test] functions, where stopping on a mistake is still a failed test.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use shellglow_policy::{
    FileSource, Layer, Origin, Policy, RawValue, Schema, Source, Status, Tighten, Value, generate,
};

#[derive(Default)]
struct Fake(BTreeMap<Layer, BTreeMap<String, RawValue>>);

impl Fake {
    fn with(mut self, layer: Layer, key: &str, value: RawValue) -> Self {
        self.0.entry(layer).or_default().insert(key.to_owned(), value);
        self
    }
}

impl Source for Fake {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        self.0.get(&layer).cloned().unwrap_or_default()
    }
}

fn text(value: &str) -> RawValue {
    RawValue::Str(value.to_owned())
}

fn raw_list(items: &[&str]) -> RawValue {
    RawValue::List(items.iter().map(|item| (*item).to_owned()).collect())
}

fn list(items: &[&str]) -> Value {
    Value::List(items.iter().map(|item| (*item).to_owned()).collect())
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// ---- schema ----

#[test]
fn embedded_schema_parses_and_is_large_enough() {
    Schema::parse(include_str!("../../../policy/schema.toml")).unwrap();
    assert!(Schema::embedded().settings().len() >= 75);
}

#[test]
fn every_setting_is_described_and_has_a_valid_default() {
    let mut keys = BTreeSet::new();
    for setting in Schema::embedded().settings() {
        assert!(keys.insert(setting.key.clone()), "{} is there twice", setting.key);
        assert!(setting.key.contains('.'), "{}", setting.key);
        assert!(!setting.title.trim().is_empty(), "{}", setting.key);
        assert!(!setting.description.trim().is_empty(), "{}", setting.key);
        assert!(!setting.category.trim().is_empty(), "{}", setting.key);
        assert!(!setting.platforms.is_empty(), "{}", setting.key);
        assert!(setting.min.is_none_or(|min| min >= 0), "{}: a DWORD has no sign", setting.key);
        setting.check(&setting.default).unwrap();
    }
}

#[test]
fn every_ai_key_can_only_be_tightened() {
    let ai: Vec<_> =
        Schema::embedded().settings().iter().filter(|s| s.key.starts_with("ai_access.")).collect();
    assert_eq!(ai.len(), 20);
    assert!(ai.iter().all(|setting| setting.tighten != Tighten::None));
}

#[test]
fn a_broken_schema_is_refused() {
    let good = "[[setting]]\nkey = \"a.b\"\ntype = \"bool\"\ndefault = true\ncategory = \"c\"\ntitle = \"t\"\ndescription = \"d\"\nplatforms = [\"linux\"]\n";
    assert!(Schema::parse(good).is_ok());
    assert!(Schema::parse(&good.replace("true", "3")).is_err(), "default of the wrong type");
    assert!(Schema::parse(&format!("{good}{good}")).is_err(), "the same key twice");
    assert!(Schema::parse("not toml").is_err());
}

// ---- precedence ----

#[test]
fn layers_win_in_order() {
    let key = "ssh.keepalive_secs";
    let user = Value::Int(50);
    // What applies without the user's own choice, and whether that choice still wins (ADR 0063).
    let layers = [
        (Layer::UserRecommended, 40, Origin::UserRecommended, true),
        (Layer::MachineRecommended, 30, Origin::MachineRecommended, true),
        (Layer::UserManaged, 20, Origin::UserManaged, false),
        (Layer::MachineManaged, 10, Origin::MachineManaged, false),
    ];
    let mut fake = Fake::default();

    let plain = Policy::load(&fake);
    assert_eq!(plain.resolve(key, None).origin, Origin::Default);
    assert_eq!(plain.resolve(key, None).as_int(), 60);
    let chosen = plain.resolve(key, Some(&user));
    assert_eq!((chosen.as_int(), chosen.origin, chosen.locked), (50, Origin::User, false));

    for (layer, seconds, origin, free) in layers {
        fake = fake.with(layer, key, RawValue::Dword(seconds));
        let policy = Policy::load(&fake);
        let start = policy.resolve(key, None);
        assert_eq!((start.as_int(), start.origin, start.locked), (i64::from(seconds), origin, !free));
        let chosen = policy.resolve(key, Some(&user));
        if free {
            assert_eq!((chosen.as_int(), chosen.origin, chosen.locked), (50, Origin::User, false));
        } else {
            assert_eq!((chosen.as_int(), chosen.origin, chosen.locked), (i64::from(seconds), origin, true));
        }
    }
}

#[test]
fn a_recommendation_is_where_a_setting_starts_and_what_it_goes_back_to() {
    let key = "ui.theme";
    let policy = Policy::load(&Fake::default().with(Layer::MachineRecommended, key, text("dark")));
    let own = Value::Str("light".into());
    assert_eq!(policy.resolve(key, None).as_str(), "dark");
    assert_eq!(policy.resolve(key, Some(&own)).as_str(), "light");
    assert_eq!(policy.recommendation(key), Some(Value::Str("dark".into())));
    // A choice that can't be used is no choice.
    assert_eq!(policy.resolve(key, Some(&Value::Str("purple".into()))).as_str(), "dark");
    // Taken back by the organisation: the person's choice stays, and the default returns without one.
    let without = Policy::default();
    assert_eq!(without.resolve(key, Some(&own)).as_str(), "light");
    assert_eq!(without.resolve(key, None).as_str(), "auto");
    assert_eq!(without.recommendation(key), None);
    // Nothing is recommended for what the organisation fixed.
    let both = Fake::default().with(Layer::MachineRecommended, key, text("dark")).with(
        Layer::UserManaged,
        key,
        text("high_contrast"),
    );
    assert_eq!(Policy::load(&both).recommendation(key), None);
    assert_eq!(Policy::load(&both).resolve(key, Some(&own)).as_str(), "high_contrast");
}

#[test]
fn a_recommended_limit_narrows_where_it_starts_never_what_the_person_or_a_managed_limit_decides() {
    let key = "ai_access.max_mode";
    let fake = Fake::default().with(Layer::MachineRecommended, key, text("read"));
    let policy = Policy::load(&fake);
    let start = policy.resolve(key, None);
    assert_eq!((start.as_str(), start.origin, start.locked), ("read", Origin::MachineRecommended, false));
    assert_eq!(policy.resolve(key, Some(&Value::Str("allow".into()))).as_str(), "allow");
    // Never looser than the default without the person's say.
    let wider = Policy::load(&Fake::default().with(Layer::MachineRecommended, key, text("allow")));
    assert_eq!(wider.resolve(key, None).as_str(), "ask");
    assert_eq!(wider.recommendation(key), None);
    let on = Policy::load(&Fake::default().with(
        Layer::MachineRecommended,
        "ai_access.enabled",
        RawValue::Dword(1),
    ));
    assert!(!on.resolve("ai_access.enabled", None).as_bool(), "only a person turns AI access on");
    // A managed limit still holds both.
    let policy = Policy::load(&fake.with(Layer::MachineManaged, key, text("ask")));
    assert_eq!(policy.resolve(key, None).as_str(), "read");
    let kept = policy.resolve(key, Some(&Value::Str("allow".into())));
    assert_eq!((kept.as_str(), kept.origin), ("ask", Origin::MachineManaged));
    // A choice that can't be read still isn't widened.
    assert_eq!(policy.resolve(key, Some(&Value::Int(3))).as_str(), "off");
}

/// What the installer for everyone writes for its three properties (packaging/windows/shellglow.wxs), as
/// packaging/windows/check.ps1 sees in the registry.
#[test]
fn what_the_installer_writes_only_suggests() {
    let key = "ai_access.enabled";
    for given in [0, 1] {
        let fake = Fake::default()
            .with(Layer::MachineRecommended, key, RawValue::Dword(given))
            .with(Layer::MachineRecommended, "updates.check", RawValue::Dword(0))
            .with(Layer::MachineRecommended, "ui.language", text("pt-PT"));
        let policy = Policy::load(&fake);
        assert!(policy.problems().is_empty(), "{:?}", policy.problems());
        assert!(!policy.resolve(key, None).as_bool(), "off until the person turns it on");
        let on = policy.resolve(key, Some(&Value::Bool(true)));
        assert_eq!((on.as_bool(), on.origin, on.locked), (true, Origin::User, false));
        let off = policy.resolve("updates.check", None);
        assert_eq!((off.as_bool(), off.locked), (false, false));
        assert!(policy.resolve("updates.check", Some(&Value::Bool(true))).as_bool());
        assert_eq!(policy.resolve("ui.language", None).as_str(), "pt-PT");
        assert_eq!(policy.resolve("ui.language", Some(&Value::Str("fr".into()))).as_str(), "fr");
    }
}

#[test]
fn one_wrong_entry_in_a_fixed_list_ignores_that_whole_policy_as_its_explanation_says() {
    // Intended, and explained to administrators by `generate::help`, the reference and the help window.
    let list = |items: &[&str]| RawValue::List(items.iter().map(ToString::to_string).collect());
    for (key, right, wrong) in [
        ("ai_access.allowed_programs", "claude-code", "claude_code"),
        ("ai_access.allowed_programs", "claude", "Claude"),
        ("ai_assist.allowed_providers", "claude_code", "claude-code"),
    ] {
        let everything = Policy::default().resolve(key, None).value;
        let good = Policy::load(&Fake::default().with(Layer::MachineManaged, key, list(&[right])));
        assert_eq!(good.resolve(key, None).value, Value::List(vec![right.into()]));
        let bad = Fake::default().with(Layer::MachineManaged, key, list(&["codex", wrong]));
        let policy = Policy::load(&bad);
        assert_eq!(policy.resolve(key, None).value, everything, "{wrong}");
        assert!(
            matches!(policy.entries(&BTreeMap::new()).first().map(|e| &e.status), Some(Status::Ignored(why)) if why.contains(wrong))
        );
        // Another policy still limits it.
        let policy = Policy::load(&bad.with(Layer::UserManaged, key, list(&["codex"])));
        assert_eq!(policy.resolve(key, None).value, Value::List(vec!["codex".into()]));
    }
}

#[test]
fn every_value_set_is_listed_with_its_source_and_whether_it_applies() {
    // ADR 0004 M8: a managed, a recommended and an invalid value, and one a stronger source overrides.
    let fake = Fake::default()
        .with(Layer::MachineManaged, "ssh.keepalive_secs", RawValue::Dword(30))
        .with(Layer::UserRecommended, "ssh.keepalive_secs", RawValue::Dword(40))
        .with(Layer::MachineRecommended, "ui.theme", text("dark"))
        .with(Layer::UserManaged, "ui.theme", text("purple"))
        .with(Layer::MachineManaged, "ai_access.web_allowed", RawValue::Dword(0))
        .with(Layer::UserManaged, "ai_access.web_allowed", RawValue::Dword(0));
    let policy = Policy::load(&fake);
    assert!(policy.present());
    assert!(!Policy::default().present());
    let all = policy.entries(&BTreeMap::new());
    let find = |layer, key: &str| all.iter().find(|e| e.layer == layer && e.key == key).unwrap().clone();
    let managed = find(Layer::MachineManaged, "ssh.keepalive_secs");
    assert_eq!((managed.value, managed.status), (Some(Value::Int(30)), Status::InEffect));
    let weaker = find(Layer::UserRecommended, "ssh.keepalive_secs");
    assert_eq!(weaker.status, Status::Overridden(Layer::MachineManaged));
    assert_eq!(find(Layer::MachineRecommended, "ui.theme").status, Status::InEffect);
    // A recommendation the person chose otherwise from says so; a managed value doesn't care.
    let own = BTreeMap::from([
        ("ui.theme".to_owned(), Value::Str("light".into())),
        ("ssh.keepalive_secs".to_owned(), Value::Int(50)),
    ]);
    let status = |layer, key: &str| {
        policy.entries(&own).into_iter().find(|e| e.layer == layer && e.key == key).unwrap().status
    };
    assert_eq!(status(Layer::MachineRecommended, "ui.theme"), Status::Chosen);
    assert_eq!(status(Layer::MachineManaged, "ssh.keepalive_secs"), Status::InEffect);
    assert_eq!(
        status(Layer::UserRecommended, "ssh.keepalive_secs"),
        Status::Overridden(Layer::MachineManaged)
    );
    let bad = find(Layer::UserManaged, "ui.theme");
    assert!(bad.value.is_none());
    assert!(matches!(bad.status, Status::Ignored(ref why) if !why.is_empty()));
    // Limits all apply together.
    assert_eq!(find(Layer::UserManaged, "ai_access.web_allowed").status, Status::InEffect);
    // Strongest first.
    assert_eq!(all.first().map(|e| e.layer), Some(Layer::MachineManaged));
    assert_eq!(all.len(), 6);
    // Even only a value that was ignored means the organisation manages this copy.
    assert!(
        Policy::load(&Fake::default().with(Layer::UserRecommended, "made.up", RawValue::Bool(true)))
            .present()
    );
}

#[test]
fn unknown_keys_resolve_to_off() {
    let resolved = Policy::default().resolve("no.such_key", Some(&Value::Bool(true)));
    assert!(!resolved.as_bool());
    assert_eq!(resolved.origin, Origin::Default);
}

#[test]
fn invalid_user_values_fall_back_to_the_default() {
    let resolved = Policy::default().resolve("ui.text_scale_percent", Some(&Value::Int(900)));
    assert_eq!((resolved.as_int(), resolved.origin), (110, Origin::Default));
}

#[test]
fn effective_lists_every_setting() {
    let user = BTreeMap::from([("ui.theme".to_owned(), Value::Str("dark".to_owned()))]);
    let all = Policy::default().effective(&user);
    assert_eq!(all.len(), Schema::embedded().settings().len());
    assert_eq!(all["ui.theme"].as_str(), "dark");
    assert_eq!(all["ui.language"].as_str(), "auto");
}

// ---- invalid values ----

#[test]
fn invalid_values_are_ignored_and_reported() {
    let fake = Fake::default()
        .with(Layer::MachineManaged, "ui.text_scale_percent", RawValue::Dword(10))
        .with(Layer::MachineManaged, "ui.theme", text("purple"))
        .with(Layer::MachineManaged, "ui.reduced_motion", RawValue::Dword(2))
        .with(Layer::MachineManaged, "terminal.font_family", RawValue::Dword(1))
        .with(Layer::MachineManaged, "vault.providers", raw_list(&["vault", "postit"]))
        .with(Layer::MachineManaged, "branding.accent", text("reddish"))
        .with(Layer::MachineManaged, "branding.support_url", text("file:///etc/passwd"))
        .with(Layer::MachineManaged, "made.up", RawValue::Bool(true))
        .with(Layer::MachineManaged, "ssh.compression", RawValue::Invalid("REG_BINARY".to_owned()))
        .with(Layer::MachineManaged, "terminal.ligatures", RawValue::Dword(1));
    let policy = Policy::load(&fake);
    assert_eq!(policy.problems().len(), 9, "{:?}", policy.problems());
    assert_eq!(policy.resolve("ui.theme", None).origin, Origin::Default);
    assert!(policy.resolve("terminal.ligatures", None).as_bool(), "the valid one still applies");
}

#[test]
fn an_invalid_value_lets_the_next_layer_apply() {
    let fake = Fake::default().with(Layer::MachineManaged, "ui.theme", text("purple")).with(
        Layer::UserManaged,
        "ui.theme",
        text("dark"),
    );
    let resolved = Policy::load(&fake).resolve("ui.theme", None);
    assert_eq!((resolved.as_str(), resolved.origin), ("dark", Origin::UserManaged));
}

#[test]
fn settings_without_a_recommended_form_ignore_one() {
    let fake = Fake::default().with(Layer::MachineRecommended, "branding.company_name", text("Acme"));
    let policy = Policy::load(&fake);
    assert_eq!(policy.resolve("branding.company_name", None).as_str(), "");
    assert_eq!(policy.problems().len(), 1);
}

// ---- tightening ----

#[test]
fn policy_cannot_turn_ai_on() {
    let on = Fake::default().with(Layer::MachineManaged, "ai_access.enabled", RawValue::Dword(1));
    let policy = Policy::load(&on);
    assert!(!policy.resolve("ai_access.enabled", None).as_bool());
    assert!(!policy.resolve("ai_access.enabled", Some(&Value::Bool(false))).as_bool());
    let kept = policy.resolve("ai_access.enabled", Some(&Value::Bool(true)));
    assert_eq!((kept.as_bool(), kept.origin, kept.locked), (true, Origin::User, false));
}

#[test]
fn policy_can_turn_ai_off_from_any_managed_layer() {
    for (layer, origin) in
        [(Layer::MachineManaged, Origin::MachineManaged), (Layer::UserManaged, Origin::UserManaged)]
    {
        let mut fake = Fake::default().with(layer, "ai_access.enabled", RawValue::Dword(0));
        if layer != Layer::MachineManaged {
            fake = fake.with(Layer::MachineManaged, "ai_access.enabled", RawValue::Dword(1));
        }
        let off = Policy::load(&fake).resolve("ai_access.enabled", Some(&Value::Bool(true)));
        assert_eq!((off.as_bool(), off.origin, off.locked), (false, origin, true));
    }
}

#[test]
fn max_mode_takes_the_stricter() {
    let key = "ai_access.max_mode";
    let policy = Policy::load(&Fake::default().with(Layer::MachineManaged, key, text("ask")));
    let mode = |value: &str| policy.resolve(key, Some(&Value::Str(value.to_owned())));
    assert_eq!(mode("allow").as_str(), "ask");
    assert_eq!(mode("allow").origin, Origin::MachineManaged);
    assert_eq!(mode("read").as_str(), "read");
    assert_eq!(mode("read").origin, Origin::User);
    assert!(!mode("read").locked, "the user may still choose something stricter");
    let off = Policy::load(&Fake::default().with(Layer::UserManaged, key, text("off")));
    assert!(off.resolve(key, None).locked);
}

#[test]
fn session_minutes_take_the_lower() {
    let key = "ai_access.max_session_minutes";
    let policy = Policy::load(&Fake::default().with(Layer::MachineManaged, key, RawValue::Dword(30)).with(
        Layer::UserManaged,
        key,
        RawValue::Dword(20),
    ));
    assert_eq!(policy.resolve(key, Some(&Value::Int(45))).as_int(), 20);
    assert_eq!(policy.resolve(key, Some(&Value::Int(45))).origin, Origin::UserManaged);
    assert_eq!(policy.resolve(key, Some(&Value::Int(5))).as_int(), 5);
}

#[test]
fn the_most_managed_policy_leaves_open_is_known_apart_from_what_a_person_chose() {
    let key = "ai_access.max_hosts";
    // Nothing managed, or only a recommendation: no ceiling.
    assert_eq!(Policy::default().ceiling(key), None);
    let advised = Policy::load(&Fake::default().with(Layer::MachineRecommended, key, RawValue::Dword(1)));
    assert_eq!(advised.ceiling(key), None);
    // Set at what the default is anyway: still the organisation's word, though it changes nothing by itself.
    let same = Policy::load(&Fake::default().with(Layer::MachineManaged, key, RawValue::Dword(1)));
    assert_eq!(same.resolve(key, None).origin, Origin::Default);
    assert_eq!(same.ceiling(key), Some(Value::Int(1)));
    // The stricter of two managed layers.
    let both = Policy::load(&Fake::default().with(Layer::MachineManaged, key, RawValue::Dword(8)).with(
        Layer::UserManaged,
        key,
        RawValue::Dword(4),
    ));
    assert_eq!(both.ceiling(key), Some(Value::Int(4)));
    // A setting that doesn't tighten has no ceiling, and an unknown one neither.
    let plain = Schema::embedded().settings().iter().find(|s| s.tighten == Tighten::None && s.enforced);
    let plain = plain.expect("a setting that is simply set").key.clone();
    assert_eq!(Policy::default().ceiling(&plain), None);
    assert_eq!(Policy::default().ceiling("no.such.key"), None);
}

#[test]
fn ai_lists_intersect() {
    let key = "ai_access.allowed_hosts";
    let policy =
        Policy::load(&Fake::default().with(Layer::MachineManaged, key, raw_list(&["web-*", "db-1"])));
    let hosts = |items: &[&str]| policy.resolve(key, Some(&list(items))).value;
    assert_eq!(policy.resolve(key, None).value, list(&["web-*", "db-1"]));
    assert_eq!(hosts(&["*"]), list(&["web-*", "db-1"]));
    assert_eq!(hosts(&["web-1", "mail"]), list(&["web-1"]));
    assert_eq!(hosts(&["db-*"]), list(&["db-1"]));
    assert_eq!(hosts(&["mail"]), list(&[]));
    assert_eq!(hosts(&[]), list(&[]));
}

#[test]
fn an_intersection_never_allows_more_than_either_side() {
    let key = "ai_access.allowed_tools";
    let policy = Policy::load(&Fake::default().with(Layer::MachineManaged, key, raw_list(&["run_*"])));
    let tools = policy.resolve(key, Some(&list(&["*_file"]))).value;
    assert_eq!(tools, list(&[]), "overlapping patterns that do not contain each other are dropped");
    let none = Policy::load(&Fake::default().with(Layer::MachineManaged, key, raw_list(&[])));
    let locked = none.resolve(key, Some(&list(&["*"])));
    assert_eq!((locked.value.clone(), locked.locked), (list(&[]), true));
}

#[test]
fn denied_commands_only_grow() {
    let key = "ai_access.denied_commands";
    let policy = Policy::load(&Fake::default().with(Layer::MachineManaged, key, raw_list(&["b", "c"])));
    assert_eq!(policy.resolve(key, Some(&list(&["a", "b"]))).value, list(&["a", "b", "c"]));
    let empty = Policy::load(&Fake::default().with(Layer::MachineManaged, key, raw_list(&[])));
    assert_eq!(empty.resolve(key, Some(&list(&["a"]))).value, list(&["a"]));
}

#[test]
fn an_invalid_user_value_for_ai_becomes_the_strictest() {
    let policy = Policy::default();
    let mode = policy.resolve("ai_access.max_mode", Some(&Value::Str("everything".to_owned())));
    assert_eq!(mode.as_str(), "off");
    let hosts = policy.resolve("ai_access.allowed_hosts", Some(&Value::Int(1)));
    assert!(hosts.as_list().is_empty());
}

// ---- files ----

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    // An earlier run with this process id may have left files in it.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("managed")).unwrap();
    std::fs::create_dir_all(dir.join("recommended")).unwrap();
    #[cfg(unix)]
    {
        // Only the owner may change policy, whatever this user's umask is.
        use std::os::unix::fs::PermissionsExt;
        for folder in ["managed", "recommended"] {
            std::fs::set_permissions(dir.join(folder), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    dir
}

/// Writes a policy file only its owner may change.
fn put(path: impl AsRef<std::path::Path>, text: &str) -> std::io::Result<()> {
    std::fs::write(&path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    }
    Ok(())
}

#[cfg(unix)]
fn owner(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).unwrap().uid()
}

/// Reads the policy below `dir`, trusting the files this test wrote as its own user.
fn source(dir: &std::path::Path) -> FileSource {
    #[cfg(unix)]
    {
        FileSource::new(dir).trusting_owner(owner(dir))
    }
    #[cfg(not(unix))]
    {
        FileSource::new(dir)
    }
}

#[test]
fn json_files_are_read_in_name_order() {
    let dir = scratch("order");
    put(dir.join("managed/20-b.json"), r#"{"ui.theme": "light"}"#).unwrap();
    put(
        dir.join("managed/10-a.json"),
        r#"{"$schema": "x", "ui.theme": "dark", "ui.reduced_motion": true, "ssh.keepalive_secs": 5}"#,
    )
    .unwrap();
    put(dir.join("managed/note.txt"), "ignored").unwrap();
    put(dir.join("recommended/a.json"), r#"{"vault.providers": ["vault"]}"#).unwrap();
    let policy = Policy::load(&source(&dir));
    assert!(policy.problems().is_empty(), "{:?}", policy.problems());
    assert_eq!(policy.resolve("ui.theme", None).as_str(), "light");
    assert!(policy.resolve("ui.reduced_motion", None).as_bool());
    assert_eq!(policy.resolve("ssh.keepalive_secs", None).as_int(), 5);
    let providers = policy.resolve("vault.providers", None);
    assert_eq!((providers.as_list().len(), providers.origin), (1, Origin::MachineRecommended));
}

#[test]
fn broken_json_files_are_reported_and_skipped() {
    let dir = scratch("broken");
    put(dir.join("managed/a.json"), "{ not json").unwrap();
    put(dir.join("managed/b.json"), "[1]").unwrap();
    put(
        dir.join("managed/c.json"),
        r#"{"ui.theme": "dark", "ssh.keepalive_secs": 1.5, "vault.providers": [1], "ssh.monitoring": 1}"#,
    )
    .unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.problems().len(), 5, "{:?}", policy.problems());
    assert_eq!(policy.resolve("ui.theme", None).as_str(), "dark");
}

#[test]
fn an_invalid_value_in_a_later_file_does_not_undo_an_earlier_one() {
    let dir = scratch("later");
    put(dir.join("managed/10.json"), r#"{"ai_access.max_mode": "read"}"#).unwrap();
    put(dir.join("managed/20.json"), r#"{"ai_access.max_mode": "reed"}"#).unwrap();
    let policy = Policy::load(&source(&dir));
    let user = Value::Str("allow".to_owned());
    assert_eq!(policy.resolve("ai_access.max_mode", Some(&user)).as_str(), "read");
    assert_eq!(policy.problems().len(), 1);
}

#[cfg(unix)]
#[test]
fn policy_anyone_on_the_computer_can_change_is_reported_and_not_used() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("open");
    let file = dir.join("managed/a.json");
    put(&file, r#"{"ui.theme": "dark"}"#).unwrap();
    set_permissions(&file, Permissions::from_mode(0o666)).unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.problems().len(), 1, "{:?}", policy.problems());
    assert_ne!(policy.resolve("ui.theme", None).origin, Origin::MachineManaged);
    // Nor a folder anyone can put a file in.
    set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
    set_permissions(dir.join("managed"), Permissions::from_mode(0o777)).unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.problems().len(), 1, "{:?}", policy.problems());
    assert_ne!(policy.resolve("ui.theme", None).origin, Origin::MachineManaged);
    set_permissions(dir.join("managed"), Permissions::from_mode(0o755)).unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.resolve("ui.theme", None).origin, Origin::MachineManaged);
}

#[cfg(unix)]
#[test]
fn policy_its_group_can_change_is_reported_and_not_used() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("group");
    let file = dir.join("managed/a.json");
    put(&file, r#"{"ui.theme": "dark"}"#).unwrap();
    set_permissions(&file, Permissions::from_mode(0o664)).unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.problems().len(), 1, "{:?}", policy.problems());
    assert_ne!(policy.resolve("ui.theme", None).origin, Origin::MachineManaged);
    set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
    set_permissions(dir.join("managed"), Permissions::from_mode(0o775)).unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.problems().len(), 1, "{:?}", policy.problems());
    assert_ne!(policy.resolve("ui.theme", None).origin, Origin::MachineManaged);
}

#[cfg(unix)]
#[test]
fn policy_that_does_not_belong_to_root_is_reported_and_not_used() {
    let dir = scratch("owner");
    put(dir.join("managed/a.json"), r#"{"ui.theme": "dark"}"#).unwrap();
    if owner(&dir) == 0 {
        return; // Run as root, every file belongs to root.
    }
    let policy = Policy::load(&FileSource::new(&dir));
    // Both folders belong to this user, not root.
    assert_eq!(policy.problems().len(), 2, "{:?}", policy.problems());
    assert!(policy.problems().iter().all(|p| p.reason.contains("root")), "{:?}", policy.problems());
    assert_ne!(policy.resolve("ui.theme", None).origin, Origin::MachineManaged);
}

#[test]
fn a_later_file_cannot_loosen_a_limit() {
    let dir = scratch("loosen");
    put(dir.join("managed/10-base.json"), r#"{"ai_access.max_mode": "read", "ai_access.enabled": false}"#)
        .unwrap();
    put(dir.join("managed/20-team.json"), r#"{"ai_access.max_mode": "allow", "ai_access.enabled": true}"#)
        .unwrap();
    let policy = Policy::load(&source(&dir));
    assert!(policy.problems().is_empty(), "{:?}", policy.problems());
    let user = Value::Str("allow".to_owned());
    assert_eq!(policy.resolve("ai_access.max_mode", Some(&user)).as_str(), "read");
    assert!(!policy.resolve("ai_access.enabled", Some(&Value::Bool(true))).as_bool());
    // A later file may still tighten.
    put(dir.join("managed/30-strict.json"), r#"{"ai_access.max_mode": "off"}"#).unwrap();
    let policy = Policy::load(&source(&dir));
    assert_eq!(policy.resolve("ai_access.max_mode", Some(&user)).as_str(), "off");
}

#[test]
fn missing_folders_mean_no_policy() {
    let policy = Policy::load(&FileSource::new("/no/such/folder/shellglow"));
    assert!(policy.problems().is_empty());
}

#[test]
fn the_platform_source_can_be_read() {
    let _ = Policy::load(shellglow_policy::default_source().as_ref());
}

// ---- generators ----

/// Checks that tags balance, attributes are quoted and every `&` is an entity. Returns all
/// (element, attribute, value) triples.
fn check_xml(xml: &str) -> Result<Vec<(String, String, String)>, String> {
    let mut rest = xml.strip_prefix("<?xml version=\"1.0\" encoding=\"utf-8\"?>").ok_or("no declaration")?;
    let mut open: Vec<String> = Vec::new();
    let mut found = Vec::new();
    let mut roots = 0;
    while let Some(start) = rest.find('<') {
        let (before, tail) = rest.split_at(start);
        entities(before)?;
        if open.is_empty() && !before.trim().is_empty() {
            return Err(format!("text outside the root: {before}"));
        }
        if let Some(comment) = tail.strip_prefix("<!--") {
            rest = &comment[comment.find("-->").ok_or("open comment")? + 3..];
            continue;
        }
        let end = tail.find('>').ok_or("open tag")?;
        let tag = &tail[1..end];
        rest = &tail[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            let last = open.pop().ok_or("closing tag without opening")?;
            if last != name {
                return Err(format!("</{name}> closes <{last}>"));
            }
            continue;
        }
        let empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let (name, mut attributes) = tag.split_once(' ').unwrap_or((tag, ""));
        if open.is_empty() {
            roots += 1;
        }
        while let Some((attribute, after)) = attributes.trim_start().split_once("=\"") {
            let (value, after) = after.split_once('"').ok_or("open attribute")?;
            entities(value)?;
            if value.contains('<') {
                return Err(format!("< in an attribute: {value}"));
            }
            found.push((name.to_owned(), attribute.to_owned(), value.to_owned()));
            attributes = after;
        }
        if !attributes.trim().is_empty() {
            return Err(format!("bad attributes in <{tag}>"));
        }
        if !empty {
            open.push(name.to_owned());
        }
    }
    if !open.is_empty() || roots != 1 || !rest.trim().is_empty() {
        return Err(format!("unbalanced: {open:?}, {roots} roots"));
    }
    Ok(found)
}

fn entities(text: &str) -> Result<(), String> {
    for part in text.split('&').skip(1) {
        if !["amp;", "lt;", "gt;", "quot;", "apos;"].iter().any(|name| part.starts_with(name)) {
            return Err(format!("bare & before {part}"));
        }
    }
    Ok(())
}

#[test]
fn the_xml_checker_finds_mistakes() {
    let declaration = "<?xml version=\"1.0\" encoding=\"utf-8\"?>";
    assert!(check_xml(&format!("{declaration}<a b=\"c\"><d/>x &amp; y</a>")).is_ok());
    for bad in ["<a><b></a></b>", "<a>x & y</a>", "<a b=c></a>", "<a>", "<a/><b/>"] {
        assert!(check_xml(&format!("{declaration}{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn admx_and_adml_ids_match() {
    let schema = Schema::embedded();
    let admx_text = generate::admx(schema);
    let admx = check_xml(&admx_text).unwrap();
    let adml = check_xml(&generate::adml(schema)).unwrap();
    let values = |xml: &[(String, String, String)], element: &str, attribute: &str| -> Vec<String> {
        xml.iter()
            .filter(|(name, attr, _)| name == element && attr == attribute)
            .map(|(_, _, value)| value.clone())
            .collect()
    };
    let unique = |items: Vec<String>| -> BTreeSet<String> {
        let set: BTreeSet<String> = items.iter().cloned().collect();
        assert_eq!(set.len(), items.len(), "an id is there twice");
        set
    };
    let referenced = |start: &str| -> BTreeSet<String> {
        admx.iter()
            .filter_map(|(_, _, value)| value.strip_prefix(start)?.strip_suffix(')').map(str::to_owned))
            .collect()
    };
    assert_eq!(referenced("$(string."), unique(values(&adml, "string", "id")));
    assert_eq!(referenced("$(presentation."), unique(values(&adml, "presentation", "id")));

    let mut element_ids = BTreeSet::new();
    for element in ["decimal", "enum", "text", "multiText"] {
        element_ids.extend(unique(values(&admx, element, "id")));
    }
    let mut reference_ids = BTreeSet::new();
    for element in ["decimalTextBox", "dropdownList", "textBox", "multiTextBox"] {
        reference_ids.extend(unique(values(&adml, element, "refId")));
    }
    assert_eq!(element_ids, reference_ids);

    let categories = unique(values(&admx, "category", "name"));
    assert!(values(&admx, "parentCategory", "ref").iter().all(|name| categories.contains(name)));
    let supported = unique(values(&admx, "definition", "name"));
    assert!(values(&admx, "supportedOn", "ref").iter().all(|name| supported.contains(name)));
}

#[test]
fn admx_has_every_setting_in_the_right_place() {
    let schema = Schema::embedded();
    let admx = check_xml(&generate::admx(schema)).unwrap();
    let policies: Vec<_> = admx.iter().filter(|(element, ..)| element == "policy").collect();
    let count = |attribute: &str, value: &str| {
        policies.iter().filter(|(_, attr, found)| attr == attribute && found == value).count()
    };
    let enforced = schema.settings().iter().filter(|s| s.enforced).count();
    let recommended = schema.settings().iter().filter(|s| s.recommended).count();
    assert_eq!(count("key", r"SOFTWARE\Policies\Shellglow"), enforced);
    assert_eq!(count("key", r"SOFTWARE\Policies\Shellglow\Recommended"), recommended);
    assert_eq!(count("class", "Both"), enforced + recommended);
    assert!(admx.iter().any(|(_, _, value)| value == "Shellglow.Policies"));
    assert!(!admx.iter().any(|(element, ..)| element == "using"), "no outside ADMX");
    for setting in schema.settings() {
        assert!(admx.iter().any(|(_, attr, value)| attr == "valueName" && *value == setting.key));
    }
}

#[test]
fn json_schema_covers_every_setting() {
    let parsed: serde_json::Value = serde_json::from_str(&generate::json_schema(Schema::embedded())).unwrap();
    assert_eq!(parsed["$schema"], "https://json-schema.org/draft/2020-12/schema");
    assert_eq!(parsed["additionalProperties"], false);
    for setting in Schema::embedded().settings() {
        assert!(parsed["properties"][&setting.key]["type"].is_string(), "{}", setting.key);
    }
}

#[test]
fn reference_covers_every_setting() {
    let docs = generate::reference(Schema::embedded());
    for setting in Schema::embedded().settings() {
        assert!(docs.contains(&format!("`{}`", setting.key)), "{}", setting.key);
    }
}

#[test]
fn every_word_the_settings_screen_shows_is_there_to_translate() {
    let words = generate::setting_words(Schema::embedded());
    let tr = |text: &str| {
        let text = text.replace('\\', "\\\\").replace('"', "\\\"").replace('{', "{{").replace('}', "}}");
        format!("@tr(\"{text}\")")
    };
    for s in Schema::embedded().settings().iter().filter(|s| s.show) {
        for text in [&s.title, &s.description, &s.category].into_iter().chain(&s.labels) {
            assert!(words.contains(&tr(text)), "{}: {text}", s.key);
        }
    }
    assert!(words.starts_with(
        "// SPDX-License-Identifier: GPL-3.0-only
"
    ));
}

#[test]
fn generators_are_deterministic() {
    let schema = Schema::embedded();
    let again = Schema::parse(include_str!("../../../policy/schema.toml")).unwrap();
    assert_eq!(generate::all(schema), generate::all(&again));
}

#[test]
fn committed_files_are_up_to_date() {
    for (path, expected) in generate::all(Schema::embedded()) {
        let committed = std::fs::read_to_string(root().join(path)).unwrap_or_default();
        assert_eq!(committed.replace("\r\n", "\n"), expected, "{path}: run shellglow-policy-gen");
    }
}

// ---- values ----

#[test]
fn values_round_trip_as_plain_json() {
    for (value, json) in [
        (Value::Bool(true), "true"),
        (Value::Int(7), "7"),
        (Value::Str("a".to_owned()), "\"a\""),
        (list(&["a", "b"]), "[\"a\",\"b\"]"),
    ] {
        assert_eq!(serde_json::to_string(&value).unwrap(), json);
        assert_eq!(serde_json::from_str::<Value>(json).unwrap(), value);
    }
}

#[test]
fn published_defaults_types_and_boundaries_agree_with_runtime_validation() {
    let schema = Schema::embedded();
    let document: serde_json::Value = serde_json::from_str(&generate::json_schema(schema)).unwrap();
    for setting in schema.settings() {
        let key = &setting.key;
        let spec = &document["properties"][key];
        let default: Value = serde_json::from_value(spec["default"].clone()).unwrap();
        assert_eq!(default, setting.default, "{key}");
        let ty = match default {
            Value::Bool(_) => "boolean",
            Value::Int(_) => "integer",
            Value::Str(_) => "string",
            Value::List(_) => {
                assert_eq!(spec["items"]["type"], "string", "{key}");
                "array"
            }
        };
        assert_eq!(spec["type"], ty, "{key}");
        assert_eq!(spec["minimum"].as_i64(), setting.min, "{key}");
        assert_eq!(spec["maximum"].as_i64(), setting.max, "{key}");
        if let Some(min) = setting.min {
            assert!(setting.check(&Value::Int(min)).is_ok(), "{key}");
            assert!(setting.check(&Value::Int(min - 1)).is_err(), "{key}");
        }
        if let Some(max) = setting.max {
            assert!(setting.check(&Value::Int(max)).is_ok(), "{key}");
            if let Some(above) = max.checked_add(1) {
                assert!(setting.check(&Value::Int(above)).is_err(), "{key}");
            }
        }
        if !setting.values.is_empty() {
            let options = if ty == "array" { &spec["items"]["enum"] } else { &spec["enum"] };
            assert_eq!(options, &serde_json::json!(setting.values), "{key}");
        }
    }
}
