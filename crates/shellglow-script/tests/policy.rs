// SPDX-License-Identifier: GPL-3.0-only
//! Scripting policy, read from the app's own settings and policy layers.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::settings::Settings;
use shellglow_core::store::Store;
use shellglow_policy::{Layer, Policy, RawValue, Schema, Source, Value};
use shellglow_script::policy::{KEYS, ScriptPolicy};
use std::collections::BTreeMap;

struct Managed(Vec<(&'static str, RawValue)>);

impl Source for Managed {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        match layer {
            Layer::MachineManaged => self.0.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            _ => BTreeMap::new(),
        }
    }
}

fn read(managed: Vec<(&'static str, RawValue)>, own: &[(&str, Value)]) -> ScriptPolicy {
    let store = Store::memory().unwrap();
    for (k, v) in own {
        store.set_setting(k, v).unwrap();
    }
    ScriptPolicy::read(&Settings::load(&store, Policy::load(&Managed(managed))).unwrap())
}

#[test]
fn every_key_is_a_setting_with_the_same_default() {
    for key in KEYS {
        assert!(Schema::embedded().setting(key).is_some(), "{key} isn't in policy/schema.toml");
    }
    let in_schema = include_str!("../../../policy/schema.toml").matches("key = \"scripts.").count();
    assert_eq!(in_schema, KEYS.len(), "a scripts.* setting nothing reads");
    assert_eq!(read(vec![], &[]), ScriptPolicy::default());
}

#[test]
fn managed_values_win_over_the_persons_own() {
    let p = read(
        vec![("scripts.enabled", RawValue::Dword(0)), ("scripts.max_targets", RawValue::Int(5))],
        &[
            ("scripts.enabled", Value::Bool(true)),
            ("scripts.max_targets", Value::Int(9000)),
            ("scripts.allow_import", Value::Bool(false)),
        ],
    );
    assert_eq!((p.enabled, p.max_targets, p.allow_import), (false, 5, false));
}

#[test]
fn a_person_cannot_vouch_for_scripts_where_the_organisation_wants_signatures() {
    let own = [
        ("scripts.trusted_signers", Value::List(vec!["mine".into()])),
        ("scripts.require_signed", Value::Bool(true)),
    ];
    // Their own rule, their own keys.
    assert_eq!(read(vec![], &own).trusted_signers, ["mine"]);
    let required = ("scripts.require_signed", RawValue::Bool(true));
    assert!(read(vec![required.clone()], &own).trusted_signers.is_empty());
    let ours = ("scripts.trusted_signers", RawValue::List(vec!["ours".into()]));
    assert_eq!(read(vec![required, ours], &own).trusted_signers, ["ours"]);
}
