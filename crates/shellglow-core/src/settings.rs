// SPDX-License-Identifier: GPL-3.0-only
//! Settings: what the person chose, under what their organisation decided.

use crate::store::Store;
use crate::{Error, Result};
use shellglow_policy::{Policy, Resolved, Schema, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

/// The accent colour a person chooses.
const ACCENT: &str = "ui.accent";

#[derive(Clone)]
pub struct Settings {
    store: Store,
    policy: Arc<Policy>,
    user: Arc<RwLock<BTreeMap<String, Value>>>,
    /// Held over both halves of a change, the file's and this copy's: two changes at once would otherwise leave
    /// one choice in the file and the other in use.
    changing: Arc<Mutex<()>>,
}

impl Settings {
    pub fn load(store: &Store, policy: Policy) -> Result<Self> {
        let mut user = BTreeMap::new();
        for (k, v) in store.settings()? {
            // Branding is only ever decided by the organisation.
            if !k.starts_with("branding.")
                && Schema::embedded().setting(&k).is_some()
                && let Ok(v) = serde_json::from_value::<Value>(v)
            {
                user.insert(k, v);
            }
        }
        Ok(Self {
            store: store.clone(),
            policy: Arc::new(policy),
            user: Arc::new(RwLock::new(user)),
            changing: Arc::default(),
        })
    }
    pub fn get(&self, key: &str) -> Resolved {
        let user = self.read().get(key).cloned();
        self.policy.resolve(key, user.as_ref())
    }
    pub fn bool(&self, key: &str) -> bool {
        self.get(key).as_bool()
    }
    pub fn int(&self, key: &str) -> i64 {
        self.get(key).as_int()
    }
    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().to_string()
    }
    pub fn list(&self, key: &str) -> Vec<String> {
        self.get(key).as_list().to_vec()
    }
    /// The accent colour in use: the one the organisation's branding sets, or else the person's own choice.
    pub fn accent(&self) -> Resolved {
        let branding = self.get("branding.accent");
        if branding.as_str().is_empty() { self.get(ACCENT) } else { branding }
    }
    /// The person's own value, before policy.
    pub fn own(&self, key: &str) -> Option<Value> {
        self.read().get(key).cloned()
    }
    /// What the organisation recommends for a setting it leaves to the person: what it starts as, and what
    /// [`Settings::reset`] goes back to.
    pub fn recommendation(&self, key: &str) -> Option<Value> {
        self.policy.recommendation(key)
    }
    /// Every policy value set, with whether it applies given the person's own choices.
    pub fn policy_entries(&self) -> Vec<shellglow_policy::Entry> {
        self.policy.entries(&self.read())
    }
    /// Change a setting. Refused when it is locked or the value doesn't fit.
    pub fn set(&self, key: &str, value: Value) -> Result<()> {
        self.may_set(key, &value)?;
        let _one = self.one_at_a_time();
        self.store.set_setting(key, &value)?;
        self.write().insert(key.into(), value);
        Ok(())
    }
    /// Turn something off that must be off from now on, whether or not that can be written down: after an error
    /// from the file it is off all the same, and [`Settings::save_off`] writes it later.
    pub fn turn_off(&self, key: &str) -> Result<()> {
        let off = Value::Bool(false);
        self.may_set(key, &off)?;
        let _one = self.one_at_a_time();
        self.write().insert(key.into(), off.clone());
        self.store.set_setting(key, &off)
    }
    /// Write down what [`Settings::turn_off`] couldn't. Nothing is written when it was turned on again since.
    pub fn save_off(&self, key: &str) -> Result<()> {
        let _one = self.one_at_a_time();
        let off = Value::Bool(false);
        if self.own(key).as_ref() != Some(&off) {
            return Ok(());
        }
        self.store.set_setting(key, &off)
    }
    fn one_at_a_time(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn may_set(&self, key: &str, value: &Value) -> Result<()> {
        let s = Schema::embedded().setting(key).ok_or_else(|| Error::NotFound(key.into()))?;
        s.check(value).map_err(Error::Invalid)?;
        let locked = if key == ACCENT { self.accent().locked } else { self.get(key).locked };
        if key.starts_with("branding.") || locked {
            return Err(Error::Denied("your organisation manages this setting".into()));
        }
        Ok(())
    }
    /// Go back to what the organisation recommends, or the default.
    pub fn reset(&self, key: &str) -> Result<()> {
        let _one = self.one_at_a_time();
        self.store.clear_setting(key)?;
        self.write().remove(key);
        Ok(())
    }
    // A panic elsewhere while the lock was held leaves the choices as they were (each change is one insert or
    // remove): poisoning is no reason to forget them, which would let a looser default through.
    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Value>> {
        self.user.read().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn write(&self) -> std::sync::RwLockWriteGuard<'_, BTreeMap<String, Value>> {
        self.user.write().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn policy(&self) -> &Policy {
        &self.policy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellglow_policy::{Layer, RawValue, Source};
    struct Managed;
    impl Source for Managed {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            match layer {
                Layer::MachineManaged => [("ssh.keepalive_secs".to_string(), RawValue::Int(30))].into(),
                _ => BTreeMap::new(),
            }
        }
    }
    #[test]
    fn policy_wins_and_locks() {
        let store = Store::memory().unwrap();
        let s = Settings::load(&store, Policy::load(&Managed)).unwrap();
        assert_eq!(s.int("ssh.keepalive_secs"), 30);
        assert!(matches!(s.set("ssh.keepalive_secs", Value::Int(90)), Err(Error::Denied(_))));
        s.set("terminal.font_size", Value::Int(16)).unwrap();
        assert!(s.set("terminal.font_size", Value::Int(9999)).is_err());
        assert!(s.set("no.such.key", Value::Bool(true)).is_err());
        let again = Settings::load(&store, Policy::default()).unwrap();
        assert_eq!(again.int("terminal.font_size"), 16);
        assert_eq!(again.int("ssh.keepalive_secs"), 60);
        again.reset("terminal.font_size").unwrap();
        assert_eq!(again.own("terminal.font_size"), None);
    }
    struct Org(Layer, &'static str, RawValue);
    impl Source for Org {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            if layer == self.0 { [(self.1.to_string(), self.2.clone())].into() } else { BTreeMap::new() }
        }
    }
    /// Each `Settings::load` is a start of the app: policy is read once, as it starts.
    #[test]
    fn a_recommendation_gives_way_to_a_choice_through_restarts_and_policy_changes() {
        const KEY: &str = "ssh.keepalive_secs";
        let store = Store::memory().unwrap();
        let start =
            |layer, n| Settings::load(&store, Policy::load(&Org(layer, KEY, RawValue::Int(n)))).unwrap();
        let s = start(Layer::MachineRecommended, 30);
        assert_eq!((s.int(KEY), s.get(KEY).locked, s.own(KEY)), (30, false, None));
        // Another recommendation applies while nothing was chosen.
        assert_eq!(start(Layer::MachineRecommended, 45).int(KEY), 45);
        s.set(KEY, Value::Int(90)).unwrap();
        assert_eq!(s.int(KEY), 90);
        assert_eq!(
            s.policy_entries().first().map(|e| e.status.clone()),
            Some(shellglow_policy::Status::Chosen)
        );
        // Kept through a restart, another recommendation, and none at all.
        assert_eq!(start(Layer::MachineRecommended, 30).int(KEY), 90);
        assert_eq!(start(Layer::UserRecommended, 45).int(KEY), 90);
        assert_eq!(Settings::load(&store, Policy::default()).unwrap().int(KEY), 90);
        // Managed policy still wins, can't be changed, and gives the choice back once it goes.
        let fixed = start(Layer::MachineManaged, 20);
        assert_eq!((fixed.int(KEY), fixed.get(KEY).locked, fixed.recommendation(KEY)), (20, true, None));
        assert!(matches!(fixed.set(KEY, Value::Int(90)), Err(Error::Denied(_))));
        let s = start(Layer::MachineRecommended, 30);
        assert_eq!(s.int(KEY), 90);
        // Given up: back to what is recommended, here and after a restart.
        assert_eq!(s.recommendation(KEY), Some(Value::Int(30)));
        s.reset(KEY).unwrap();
        assert_eq!(s.int(KEY), 30);
        assert_eq!(start(Layer::MachineRecommended, 30).int(KEY), 30);
        assert_eq!(Settings::load(&store, Policy::default()).unwrap().int(KEY), 60);
    }
    #[test]
    fn a_person_s_accent_gives_way_to_the_organisation_s() {
        struct Accent;
        impl Source for Accent {
            fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
                match layer {
                    Layer::MachineManaged => {
                        [("branding.accent".to_string(), RawValue::Str("#2255aa".into()))].into()
                    }
                    _ => BTreeMap::new(),
                }
            }
        }
        let store = Store::memory().unwrap();
        let s = Settings::load(&store, Policy::default()).unwrap();
        assert_eq!(s.accent().as_str(), "");
        s.set("ui.accent", Value::Str("#4c8dff".into())).unwrap();
        assert_eq!(s.accent().as_str(), "#4c8dff");
        assert!(!s.accent().locked);
        assert!(matches!(s.set("ui.accent", Value::Str("blue".into())), Err(Error::Invalid(_))));
        let s = Settings::load(&store, Policy::load(&Accent)).unwrap();
        assert_eq!(s.accent().as_str(), "#2255aa");
        assert!(s.accent().locked);
        assert!(matches!(s.set("ui.accent", Value::Str(String::new())), Err(Error::Denied(_))));
    }
    #[test]
    fn choices_made_at_once_are_the_same_in_use_and_in_the_file() {
        const KEY: &str = "terminal.font_size";
        let store = Store::memory().unwrap();
        let s = Settings::load(&store, Policy::default()).unwrap();
        for _ in 0..50 {
            std::thread::scope(|t| {
                for n in 10..14 {
                    let s = s.clone();
                    t.spawn(move || if n == 13 { s.reset(KEY) } else { s.set(KEY, Value::Int(n)) }.unwrap());
                }
            });
            let again = Settings::load(&store, Policy::default()).unwrap();
            assert_eq!(s.own(KEY), again.own(KEY));
        }
    }
    #[test]
    fn a_choice_outlives_a_panic_while_the_lock_was_held() {
        let s = Settings::load(&Store::memory().unwrap(), Policy::default()).unwrap();
        s.set("ai_access.max_mode", Value::Str("read".into())).unwrap();
        let other = s.clone();
        let _ = std::thread::spawn(move || {
            let _held = other.user.write();
            panic!("broke while holding the lock");
        })
        .join();
        assert!(s.user.is_poisoned());
        assert_eq!(s.text("ai_access.max_mode"), "read", "not the looser default");
        s.set("terminal.font_size", Value::Int(16)).unwrap();
        assert_eq!(s.int("terminal.font_size"), 16);
    }
}
