// SPDX-License-Identifier: GPL-3.0-only
//! The built-in vault: named secrets in the system keychain. Long ones (private keys) are kept in pieces,
//! because some keychains limit how long an entry may be.

use super::keychain::Keychain;
use super::{ProviderStatus, SecretName, SecretProvider};
use crate::model::new_id;
use crate::secret::{Secret, SecretRef};
use crate::{Error, Result};
use std::sync::{Arc, Mutex, PoisonError};
use zeroize::Zeroizing;

pub struct KeychainVault {
    keychain: Arc<dyn Keychain>,
    /// One change at a time, so the list of names stays right.
    changing: Mutex<()>,
}

const NAMES: &str = "names";
const WHOLE: &str = "w:";
const PIECES: &str = "p:";

impl KeychainVault {
    pub fn new(keychain: Arc<dyn Keychain>) -> Self {
        Self { keychain, changing: Mutex::new(()) }
    }

    fn name<'a>(&self, r: &'a SecretRef) -> Result<&'a str> {
        let SecretRef::Vault(id) = r else {
            return Err(Error::Invalid("that isn't a vault reference".into()));
        };
        if id.is_empty() || id.len() > 128 || id.trim() != id || id.chars().any(char::is_control) {
            return Err(Error::Invalid("a vault name is 1 to 128 visible characters".into()));
        }
        Ok(id)
    }

    /// Where the pieces of a stored value are.
    fn pieces(head: &Secret) -> Vec<String> {
        head.expose()
            .strip_prefix(PIECES)
            .and_then(|p| p.split_once(':'))
            .and_then(|(set, n)| n.parse::<usize>().ok().map(|n| (set, n)))
            .map(|(set, n)| (0..n.min(1000)).map(|i| format!("piece/{set}/{i}")).collect())
            .unwrap_or_default()
    }

    fn read(&self, name: &str) -> Result<Option<Secret>> {
        let Some(head) = self.keychain.get(name)? else { return Ok(None) };
        if let Some(v) = head.expose().strip_prefix(WHOLE) {
            return Ok(Some(Secret::new(v)));
        }
        let mut parts = Vec::new();
        for p in Self::pieces(&head) {
            let part = self.keychain.get(&p)?;
            parts.push(part.ok_or_else(|| Error::Store("part of the secret is missing".into()))?);
        }
        if parts.is_empty() {
            return Err(Error::Store("the stored secret can't be read".into()));
        }
        // Exactly enough room, so no half-filled copies are left behind while it grows.
        let mut all = Zeroizing::new(String::with_capacity(parts.iter().map(|p| p.expose().len()).sum()));
        for p in &parts {
            all.push_str(p.expose());
        }
        Ok(Some(Secret::new(std::mem::take(&mut *all))))
    }

    fn write(&self, name: &str, value: &Secret) -> Result<()> {
        let old = self.keychain.get(name)?;
        let max = self.keychain.max_len();
        if value.expose().len().saturating_add(WHOLE.len()) <= max {
            let mut head = Zeroizing::new(String::with_capacity(value.expose().len() + WHOLE.len()));
            head.push_str(WHOLE);
            head.push_str(value.expose());
            self.keychain.set(name, &Secret::new(std::mem::take(&mut *head)))?;
        } else {
            let set = new_id();
            let mut rest = value.expose();
            let mut n = 0;
            while !rest.is_empty() {
                let mut end = max.min(rest.len());
                while !rest.is_char_boundary(end) {
                    end -= 1;
                }
                let (piece, after) = rest.split_at(end);
                if piece.is_empty() {
                    return Err(Error::Store("the system keychain holds too little".into()));
                }
                self.keychain.set(&format!("piece/{set}/{n}"), &Secret::new(piece))?;
                rest = after;
                n += 1;
            }
            // The new pieces count only once this is written, so a crash keeps the old value.
            self.keychain.set(name, &Secret::new(format!("{PIECES}{set}:{n}")))?;
        }
        for p in old.iter().flat_map(Self::pieces) {
            self.keychain.delete(&p)?;
        }
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<()> {
        let old = self.keychain.get(name)?;
        self.keychain.delete(name)?;
        for p in old.iter().flat_map(Self::pieces) {
            self.keychain.delete(&p)?;
        }
        Ok(())
    }

    /// Something Shellglow keeps for itself, such as how to sign in to a password manager. No list shows
    /// these and no reference reaches them.
    pub fn own(&self, name: &str) -> Result<Option<Secret>> {
        self.read(&own(name))
    }
    pub fn keep_own(&self, name: &str, value: &Secret) -> Result<()> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        self.write(&own(name), value)
    }
    /// Forgetting what isn't there is fine.
    pub fn forget_own(&self, name: &str) -> Result<()> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        self.remove(&own(name))
    }
    /// Keep (`Some`) and forget (`None`) several of those at once. Where the store writes them together (the
    /// vault file), all of them or none are, so they are never read half changed.
    pub fn keep_own_all(&self, values: &[(&str, Option<&Secret>)]) -> Result<()> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let max = self.keychain.max_len();
        // Only values kept whole are written together; one kept in pieces is written in turn.
        if values.iter().any(|(_, v)| v.is_some_and(|v| v.expose().len().saturating_add(WHOLE.len()) > max)) {
            for (name, value) in values {
                match value {
                    Some(v) => self.write(&own(name), v)?,
                    None => self.remove(&own(name))?,
                }
            }
            return Ok(());
        }
        let names: Vec<String> = values.iter().map(|(name, _)| own(name)).collect();
        let mut old = Vec::new();
        for name in &names {
            old.extend(self.keychain.get(name)?.iter().flat_map(Self::pieces));
        }
        let heads: Vec<Option<Secret>> = values
            .iter()
            .map(|(_, v)| {
                v.map(|v| {
                    let mut head = Zeroizing::new(String::with_capacity(v.expose().len() + WHOLE.len()));
                    head.push_str(WHOLE);
                    head.push_str(v.expose());
                    Secret::new(std::mem::take(&mut *head))
                })
            })
            .collect();
        let mut changes: Vec<(&str, Option<&Secret>)> =
            names.iter().map(String::as_str).zip(heads.iter().map(Option::as_ref)).collect();
        changes.extend(old.iter().map(|p| (p.as_str(), None)));
        self.keychain.change_all(&changes)
    }

    fn names(&self) -> Result<Vec<String>> {
        match self.read(NAMES)? {
            Some(text) => serde_json::from_str(text.expose())
                .map_err(|_| Error::Store("the vault's list of names can't be read".into())),
            None => Ok(Vec::new()),
        }
    }
}

fn entry(id: &str) -> String {
    format!("vault/{id}")
}

fn own(name: &str) -> String {
    format!("own/{name}")
}

impl SecretProvider for KeychainVault {
    fn id(&self) -> &'static str {
        "vault"
    }

    fn get(&self, reference: &SecretRef) -> Result<Secret> {
        let id = self.name(reference)?;
        self.read(&entry(id))?.ok_or_else(|| Error::NotFound(format!("the vault has no secret called {id}")))
    }

    fn put(&self, reference: &SecretRef, value: &Secret) -> Result<()> {
        let id = self.name(reference)?;
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut names = self.names()?;
        if !names.iter().any(|n| n == id) {
            // Listed first: a listed name without a value can be removed, the other way round it is lost.
            names.push(id.to_string());
            names.sort();
            self.write(NAMES, &Secret::new(serde_json::to_string(&names)?))?;
        }
        self.write(&entry(id), value)
    }

    fn delete(&self, reference: &SecretRef) -> Result<()> {
        let id = self.name(reference)?;
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        self.remove(&entry(id))?;
        let mut names = self.names()?;
        names.retain(|n| n != id);
        self.write(NAMES, &Secret::new(serde_json::to_string(&names)?))
    }

    fn list(&self) -> Result<Vec<SecretName>> {
        Ok(self.names()?.into_iter().map(|n| SecretName::new(SecretRef::Vault(n.clone()), n)).collect())
    }

    fn status(&self) -> ProviderStatus {
        match self.keychain.get(NAMES) {
            Ok(_) => ProviderStatus::Ready,
            Err(e) => ProviderStatus::SignedOut(e.to_string()),
        }
    }
}
