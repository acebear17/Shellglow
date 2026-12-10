// SPDX-License-Identifier: GPL-3.0-only
//! Shellglow's own files, through the public interface.

use shellglow_core::Error;
use shellglow_core::export::*;
use shellglow_core::import::{Format, detect, import_any, merge};
use shellglow_core::model::*;
use shellglow_core::secret::SecretRef;

/// A bundle with one of everything.
fn sample() -> Bundle {
    let mut group = Group { id: "g".into(), name: "Prod".into(), ..Group::default() };
    group.options.port = Some(2222);
    group.options.startup_snippet = Some("s".into());
    let mut web = Host {
        id: "web".into(),
        label: "joe@web.example.com".into(),
        address: "web.example.com".into(),
        group: Some("g".into()),
        favorite: true,
        last_used: 9,
        ..Host::default()
    };
    web.options.username = Some("joe".into());
    web.options.password = Some(SecretRef::Vault("web".into()));
    web.options.jump = Some(vec!["hop".into(), "missing".into()]);
    web.options.proxy = Some(Proxy::Socks5 {
        host: "p".into(),
        port: 1080,
        user: Some("joe".into()),
        password: Some(SecretRef::Vault("p".into())),
    });
    let mut hop =
        Host { id: "hop".into(), label: "hop".into(), address: "hop.example.com".into(), ..Host::default() };
    hop.options.identity = Some("i".into());
    let other = Host { id: "other".into(), label: "other".into(), address: "o".into(), ..Host::default() };
    Bundle {
        hosts: vec![web, hop, other],
        groups: vec![group],
        identities: vec![Identity {
            id: "i".into(),
            label: "ops".into(),
            username: "ops".into(),
            password: Some(SecretRef::OnePassword("op://v/i/f".into())),
            key: Some("k".into()),
        }],
        keys: vec![Key {
            id: "k".into(),
            label: "id".into(),
            path: Some("~/.ssh/id".into()),
            private: Some(SecretRef::Vault("k".into())),
            ..Key::default()
        }],
        snippets: vec![Snippet {
            id: "s".into(),
            label: "up".into(),
            script: "uptime".into(),
            targets: vec!["web".into()],
            ..Snippet::default()
        }],
        forwards: vec![Forward {
            id: "f".into(),
            host: "web".into(),
            bind_port: 1,
            auto_start: true,
            ..Forward::default()
        }],
        macros: vec![Macro {
            id: "m".into(),
            label: "m".into(),
            steps: vec![MacroStep::Type { text: "x".into() }],
            ..Macro::default()
        }],
        known_hosts: vec![KnownHost {
            id: "kh".into(),
            host: "web.example.com".into(),
            ..KnownHost::default()
        }],
        ..Bundle::default()
    }
}

#[test]
fn bundles_round_trip() {
    let json = to_json(&sample()).unwrap();
    assert!(json.contains("\"shellglow\": 2"));
    assert_eq!(from_json(&json).unwrap(), sample());
    // Fields a newer or older file lacks take their defaults.
    let small = from_json(r#"{"shellglow":1,"hosts":[{"id":"a","address":"x"}]}"#).unwrap();
    assert_eq!(small.hosts[0].protocol, Protocol::Ssh);
}

#[test]
fn bundles_are_written_as_toml_version_2_and_read_back() {
    // ADR 0004 #3: TOML, version 2; a full bundle survives the round trip.
    let text = to_toml(&sample()).unwrap();
    assert!(text.starts_with("shellglow = 2\n"), "{text}");
    assert!(!text.trim_start().starts_with('{'));
    assert_eq!(from_text(&text).unwrap(), sample());
    assert_eq!(detect(text.as_bytes(), "all.shellglow"), Some(Format::Shellglow));
    assert_eq!(import_any(text.as_bytes(), "all.shellglow").unwrap().hosts.len(), sample().hosts.len());
    // A version 1 JSON file still imports.
    let v1 = r#"{"shellglow":1,"hosts":[{"id":"a","label":"old","address":"x"}]}"#;
    assert_eq!(from_text(v1).unwrap().hosts[0].label, "old");
    assert_eq!(import_any(v1.as_bytes(), "old.shellglow").unwrap().hosts.len(), 1);
    // Newer than this version, or not ours, is refused.
    assert!(matches!(from_text("shellglow = 3\n"), Err(Error::Unsupported(_))));
    for bad in ["", "x = 1\n", "shellglow = 0\n", "shellglow = \"two\"\n", "[[hosts]]\nid = \"a\"\n"] {
        assert!(matches!(from_text(bad), Err(Error::Invalid(_))), "{bad}");
    }
}

#[test]
fn a_toml_file_holding_a_plain_secret_is_refused_and_not_repeated() {
    let text = "shellglow = 2\n\n[[hosts]]\nid = \"a\"\naddress = \"x\"\n\n[hosts.options]\npassword = \"hunter2\"\n";
    let e = from_text(text).unwrap_err().to_string();
    assert!(!e.contains("hunter2"), "{e}");
    let e = import_any(text.as_bytes(), "a.shellglow").unwrap_err().to_string();
    assert!(!e.contains("hunter2"), "{e}");
    // A secret in free-form settings is dropped, as in JSON.
    let extra = "shellglow = 2\n\n[[hosts]]\nid = \"a\"\n\n[hosts.extra]\napi_token = \"hunter2\"\n";
    assert!(from_text(extra).unwrap().hosts[0].extra.is_empty());
}

#[test]
fn bundles_from_elsewhere_or_the_future_are_refused() {
    assert!(matches!(from_json(r#"{"shellglow":3}"#), Err(Error::Unsupported(_))));
    for bad in ["{}", "[]", "", "nope", r#"{"hosts":[]}"#, r#"{"shellglow":0}"#] {
        assert!(matches!(from_json(bad), Err(Error::Invalid(_))), "{bad}");
    }
}

#[test]
fn a_plain_password_in_a_bundle_is_refused_and_not_repeated() {
    let json = r#"{"shellglow":1,"hosts":[{"options":{"password":"hunter2"}}]}"#;
    let e = from_json(json).unwrap_err().to_string();
    assert!(!e.contains("hunter2"), "{e}");
}

#[test]
fn secrets_in_extra_settings_are_not_written_or_read() {
    let mut b = sample();
    b.hosts[0].extra.insert("rdp_Password".into(), "hunter2".into());
    b.hosts[0].extra.insert("region".into(), "eu".into());
    b.keys[0].path = Some("-----BEGIN PRIVATE KEY-----".into());
    let json = to_json(&b).unwrap();
    assert!(!json.contains("hunter2") && !json.contains("PRIVATE KEY"));
    assert!(json.contains("region"));
    let read = from_json(r#"{"shellglow":1,"hosts":[{"extra":{"api_token":"hunter2"}}]}"#).unwrap();
    assert!(read.hosts[0].extra.is_empty());
}

#[test]
fn groups_and_sign_ins_hand_settings_down() {
    let b = sample();
    let web = b.effective_options(&b.hosts[0]);
    assert_eq!((web.port, web.username.as_deref()), (Some(2222), Some("joe")));
    let hop = b.effective_options(&b.hosts[1]);
    assert_eq!((hop.username.as_deref(), hop.key.as_deref()), (Some("ops"), Some("k")));
    // Groups in a loop end.
    let mut looped = sample();
    looped.groups[0].parent = Some("g".into());
    assert_eq!(looped.folder_of(&looped.hosts[0]), ["Prod"]);
}

#[test]
fn a_host_file_holds_the_host_and_what_it_needs() {
    let text = host_to_file(&sample(), "web").unwrap();
    let (host, b) = host_from_file(&text).unwrap();
    assert_eq!((host.id.as_str(), host.options.port, host.group.as_deref()), ("web", Some(2222), None));
    assert_eq!(host.options.jump.unwrap(), ["hop"]);
    let ids: Vec<_> = b.hosts.iter().map(|h| h.id.as_str()).collect();
    assert_eq!(ids, ["web", "hop"]);
    assert_eq!((b.identities.len(), b.keys.len(), b.snippets.len(), b.forwards.len()), (1, 1, 1, 1));
    assert!(b.groups.is_empty() && b.macros.is_empty() && b.known_hosts.is_empty());
    assert!(b.snippets[0].targets.is_empty());
    assert!(matches!(host_to_file(&sample(), "nobody"), Err(Error::NotFound(_))));
    assert!(host_from_file(r#"{"shellglow":1}"#).is_err());
    // Written as TOML.
    assert!(text.starts_with("shellglow = 2\n"));
}

#[test]
fn a_host_file_can_be_imported() {
    let text = host_to_file(&sample(), "web").unwrap();
    assert_eq!(detect(text.as_bytes(), "web.shellglow"), Some(Format::Shellglow));
    let mut mine = Bundle::default();
    let r = merge(&mut mine, import_any(text.as_bytes(), "web.shellglow").unwrap());
    assert_eq!(r.added.len(), 2);
    let again = merge(&mut mine, import_any(text.as_bytes(), "web.shellglow").unwrap());
    assert_eq!((again.added.len(), again.updated.len(), again.skipped.len()), (0, 0, 2));
}

#[test]
fn an_imported_id_that_is_taken_gets_a_new_one() {
    let mut mine = Bundle {
        hosts: vec![Host {
            id: "web".into(),
            label: "mine".into(),
            address: "mine".into(),
            ..Host::default()
        }],
        ..Bundle::default()
    };
    mine.groups.push(Group {
        id: "x".into(),
        name: "x".into(),
        options: Options { key: Some("k".into()), ..Options::default() },
        ..Group::default()
    });
    mine.keys.push(Key {
        id: "k".into(),
        label: "another".into(),
        path: Some("/mine".into()),
        ..Key::default()
    });
    merge(&mut mine, sample().into());
    let web = mine.hosts.iter().find(|h| h.address == "web.example.com").unwrap();
    assert_ne!(web.id, "web");
    assert_eq!(mine.forwards[0].host, web.id);
    assert_eq!(mine.snippets[0].targets, std::slice::from_ref(&web.id));
    // My own group still has my own key; the new sign-in has the new one.
    assert_eq!(mine.groups[0].options.key.as_deref(), Some("k"));
    let new_key = mine.keys.iter().find(|k| k.path.as_deref() == Some("~/.ssh/id")).unwrap();
    assert_eq!(mine.identities[0].key.as_ref(), Some(&new_key.id));
    assert_ne!(new_key.id, "k");
}

#[test]
fn stripping_takes_out_what_is_personal() {
    let mut b = sample();
    b.strip_personal(Strip { secrets: true, usernames: false });
    let text = to_json(&b).unwrap();
    assert!(!text.contains("vault:") && !text.contains("op://") && !text.contains(".ssh/id"), "{text}");
    assert!(b.keys.is_empty() && b.identities.is_empty());
    assert_eq!(b.hosts[0].options.username.as_deref(), Some("joe"));
    assert_eq!((b.hosts[0].favorite, b.hosts[0].last_used), (false, 0));

    let mut b = sample();
    b.strip_personal(Strip { secrets: true, usernames: true });
    let text = to_json(&b).unwrap();
    assert!(!text.contains("joe") && !text.contains("ops"), "{text}");
    assert_eq!(b.hosts[0].label, "web.example.com");

    let mut b = sample();
    b.strip_personal(Strip::default());
    assert!(b.hosts[0].options.password.is_some() && b.keys.len() == 1);
}

#[test]
fn stripping_user_names_leaves_no_home_folder_in_key_files() {
    let mut b = sample();
    b.keys = vec![
        Key {
            id: "k1".into(),
            label: "work".into(),
            public: "ssh-ed25519 AAAAC3Nza joe@laptop".into(),
            path: Some("/home/joe/.ssh/id_work".into()),
            certificate: Some(r"C:\Users\joe\.ssh\id_work-cert.pub".into()),
            ..Key::default()
        },
        Key {
            id: "k2".into(),
            label: "signed".into(),
            certificate: Some("ssh-ed25519-cert-v01@openssh.com AAAAIHNzaC1lZDI1NTE5 joe@laptop".into()),
            ..Key::default()
        },
    ];
    b.strip_personal(Strip { secrets: false, usernames: true });
    let text = to_json(&b).unwrap();
    assert!(!text.contains("joe"), "{text}");
    assert_eq!(b.keys[0].path.as_deref(), Some("id_work"));
    assert_eq!(b.keys[0].certificate.as_deref(), Some("id_work-cert.pub"));
    assert_eq!(b.keys[0].public, "ssh-ed25519 AAAAC3Nza");
    assert_eq!(b.keys[1].certificate, None);
    b.keys[0].certificate = Some("ssh-work-cert.pub".into());
    b.strip_personal(Strip { secrets: false, usernames: true });
    assert_eq!(b.keys[0].certificate.as_deref(), Some("ssh-work-cert.pub"));
}

#[test]
fn files_that_start_programs_say_so() {
    let mut b = sample();
    b.hosts[2].options.proxy = Some(Proxy::Command { command: "nc %host %port".into() });
    let found = import_any(to_json(&b).unwrap().as_bytes(), "team.shellglow").unwrap();
    assert!(
        found.warnings.iter().any(|w| w.contains("other") && w.contains("nc %host %port")),
        "{:?}",
        found.warnings
    );
}

#[test]
fn files_from_before_the_new_name_are_read() {
    let old = r#"{"shellyard":1,"hosts":[{"id":"a","label":"old","address":"x"}]}"#;
    assert_eq!(detect(old.as_bytes(), "old.shellyard"), Some(Format::Shellglow));
    assert_eq!(from_json(old).unwrap().hosts[0].label, "old");
    assert_eq!(import_any(old.as_bytes(), "old.shellyard").unwrap().hosts.len(), 1);
    assert!(matches!(from_json(r#"{"shellyard":3}"#), Err(Error::Unsupported(_))));
}
