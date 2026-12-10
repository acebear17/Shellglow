// SPDX-License-Identifier: GPL-3.0-only
//! Settings: what the person chose, under what their organisation decided.

use crate::store::Store;
use crate::{Error, Result};
use shellglow_policy::{Policy, Resolved, Schema, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct Settings {
    store: Store,
    policy: Arc<Policy>,
    user: Arc<RwLock<BTreeMap<String, Value>>>,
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
        Ok(Self { store: store.clone(), policy: Arc::new(policy), user: Arc::new(RwLock::new(user)) })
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
    /// The person's own value, before policy.
    pub fn own(&self, key: &str) -> Option<Value> {
        self.read().get(key).cloned()
    }
    /// Change a setting. Refused when it is locked or the value doesn't fit.
    pub fn set(&self, key: &str, value: Value) -> Result<()> {
        let s = Schema::embedded().setting(key).ok_or_else(|| Error::NotFound(key.into()))?;
        s.check(&value).map_err(Error::Invalid)?;
        if key.starts_with("branding.") || self.get(key).locked {
            return Err(Error::Denied("your organisation manages this setting".into()));
        }
        self.store.set_setting(key, &value)?;
        self.write().insert(key.into(), value);
        Ok(())
    }
    /// Go back to the default.
    pub fn reset(&self, key: &str) -> Result<()> {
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
