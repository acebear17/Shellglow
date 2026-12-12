// SPDX-License-Identifier: GPL-3.0-only
//! Logins kept in password managers, offered when a host's sign-in is asked for, and a host linked to one
//! (ADR 0025). Only names, user names and addresses cross here; a password is read through its reference,
//! off the window's thread, once the person picks a login, and goes straight to the connection. Nothing of
//! it reaches AI access: questions aren't offered there.

use super::{Core, Event, Pending, Toast};
use crate::live::lock;
use crate::model::{Host, Id};
use crate::secret::{Secret, SecretRef};
use crate::secrets::logins::{self, Login};
use crate::secrets::{AtHost, SecretName};
use crate::session::{Answer, Question};
use crate::{Error, Result};
use std::sync::{Arc, Weak};

/// A login to link to its host once the sign-in it answered works: references and a user name only.
pub(super) struct LinkAfter {
    pending: Pending,
    user: String,
    reference: SecretRef,
}

/// Says when what is being waited for is no longer wanted.
pub(super) type Cancelled = Arc<dyn Fn() -> bool + Send + Sync>;

impl Core {
    /// What the password managers hosts may use list, as the organisation allows it (ADR 0006 P5).
    async fn listed_logins(&self) -> Vec<(&'static str, SecretName)> {
        if !self.can_refer_secrets() {
            return Vec::new();
        }
        let secrets = self.secrets.clone();
        let listed =
            tokio::task::spawn_blocking(move || secrets.logins()).await.unwrap_or_else(|_| Arc::from([]));
        listed.iter().filter(|(_, n)| self.source_allowed(&n.reference).is_ok()).cloned().collect()
    }

    /// Every login the password managers list, by name: for picking one by hand.
    pub async fn logins(&self) -> Vec<Login> {
        logins::every(&self.listed_logins().await)
    }

    /// The logins kept for the host at `address`, reached on `port`, those for `user` first.
    pub async fn logins_for(&self, address: &str, port: u16, user: &str) -> Vec<Login> {
        self.found_for(address, port, user, Arc::new(|| false)).await.0
    }

    /// The logins kept for a host, those for `user` first, and the managers whose database is locked. The
    /// managers that list everything and those asked one host at a time are asked side by side; the latter may
    /// wait for the person, until `cancelled` says so.
    async fn found_for(
        &self,
        address: &str,
        port: u16,
        user: &str,
        cancelled: Cancelled,
    ) -> (Vec<Login>, Vec<&'static str>) {
        let (mut listed, at) = tokio::join!(self.listed_logins(), self.logins_at(address, port, cancelled));
        listed.extend(at.found);
        (logins::matching(&listed, address, port, user), at.locked)
    }

    /// What the managers asked one host at a time (KeePassXC, ADR 0031) keep for this host, as the organisation
    /// allows it. Asked each time, off the window's thread; never kept.
    async fn logins_at(&self, address: &str, port: u16, cancelled: Cancelled) -> AtHost {
        if !self.can_refer_secrets() {
            return AtHost::default();
        }
        let (secrets, address) = (self.secrets.clone(), address.to_string());
        let found = tokio::task::spawn_blocking(move || secrets.logins_at(&address, port, &*cancelled)).await;
        let mut at = found.unwrap_or_default();
        at.found.retain(|(_, n)| self.source_allowed(&n.reference).is_ok());
        at
    }

    /// Whether the question `id` is no longer waiting: answered, or its connection gone.
    pub(super) fn gone(core: &Weak<Core>, id: u64) -> bool {
        core.upgrade().is_none_or(|c| !lock(&c.waiting).iter().any(|(p, _)| p.id == id))
    }

    /// The saved host a question's connection is for, if it can be linked to a login.
    pub(super) fn question_host(&self, session: &str) -> Option<Id> {
        self.session(session)
            .and_then(|l| l.host.clone())
            .or_else(|| self.desktop(session).map(|d| d.host.clone()))
    }

    /// Look for logins kept for a sign-in's host, and offer them with its question, saying which managers are
    /// locked. Looking stops once the question goes.
    pub(super) async fn offer_logins(&self, id: u64, question: &Question) {
        let Question::SignIn { host, port, user, .. } = question else { return };
        let me = self.me.clone();
        let (found, locked) = self.found_for(host, *port, user, Arc::new(move || Self::gone(&me, id))).await;
        if found.is_empty() && locked.is_empty() {
            return;
        }
        self.offer(id, None, found, locked);
    }

    fn offer(&self, id: u64, host: Option<Id>, found: Vec<Login>, locked: Vec<&'static str>) {
        let offered = {
            let mut waiting = lock(&self.waiting);
            let p = waiting.iter_mut().find(|(p, _)| p.id == id);
            p.map(|(p, _)| {
                p.logins = found;
                p.locked = locked;
                if host.is_some() {
                    p.host = host;
                }
            })
            .is_some()
        };
        if offered {
            self.tell(Event::Ask(id));
        }
    }

    /// Offer logins with a question, as finding them does.
    #[doc(hidden)]
    pub fn offer_for_test(&self, id: u64, host: Option<Id>, found: Vec<Login>) {
        self.offer(id, host, found, Vec::new());
    }

    /// Say with a question that these managers are locked, as finding logins does.
    #[doc(hidden)]
    pub fn locked_for_test(&self, id: u64, locked: Vec<&'static str>) {
        self.offer(id, None, Vec::new(), locked);
    }

    /// Whether the host a question is for can be linked to a login: one of the person's own.
    pub fn linkable(&self, p: &Pending) -> bool {
        p.host.as_deref().is_some_and(|h| !crate::managed::is_managed(h) && self.host(h).is_some())
    }

    /// Answer a sign-in with a login offered for it: its password is read from the manager, off the window's
    /// thread, and handed to the connection; it is never shown. With `link`, the host keeps the login's
    /// reference and the user name, so the next sign-in uses it by itself. Only a login offered for this
    /// question is used.
    pub fn answer_with_login(&self, id: u64, user: &str, reference: &SecretRef, link: bool) -> Result<()> {
        let p = self.questions().into_iter().find(|p| p.id == id);
        let p = p.ok_or_else(|| Error::NotFound("that question".into()))?;
        if !p.logins.iter().any(|l| l.reference == *reference) {
            return Err(Error::Denied("that login wasn't offered for this host".into()));
        }
        if user.trim().is_empty() {
            return Err(Error::Invalid("a user name is needed".into()));
        }
        let core = self.arc()?;
        let (user, reference) = (user.trim().to_string(), reference.clone());
        // The manager may wait for the person (KeePassXC opening its database): no longer once the sign-in goes.
        let me = self.me.clone();
        let cancelled: Cancelled = Arc::new(move || Self::gone(&me, id));
        self.runtime.spawn(async move {
            let password = match core.secret_until(&reference, cancelled).await {
                Ok(Some(password)) => password,
                Ok(None) => return core.ask_again(id, "the password manager gave nothing".into()),
                Err(e) => return core.ask_again(id, e.to_string()),
            };
            // Linked only once the sign-in worked: a wrong login is never kept for the host.
            if link {
                core.link_when_signed_in(p, &user, &reference);
            }
            core.answer(id, Answer::Text(vec![Secret::new(user), password]));
        });
        Ok(())
    }

    /// Keep a login to link to its host once the sign-in it answered works ([`Core::sign_in_ended`]). One per
    /// connection: a later one replaces it.
    fn link_when_signed_in(&self, p: Pending, user: &str, reference: &SecretRef) {
        let mut links = lock(&self.links_after);
        links.retain(|l| l.pending.session != p.session);
        links.push(LinkAfter { pending: p, user: user.to_string(), reference: reference.clone() });
    }

    /// A connection's sign-in ended: when it `worked`, the host is linked to the login the person asked for;
    /// otherwise (refused, failed, asked again, closed) that link is dropped.
    pub(super) fn sign_in_ended(&self, session: &str, worked: bool) {
        let ended: Vec<LinkAfter> = {
            let mut links = lock(&self.links_after);
            let (ended, kept) =
                std::mem::take(&mut *links).into_iter().partition(|l| l.pending.session == session);
            *links = kept;
            ended
        };
        for l in ended.into_iter().filter(|_| worked) {
            if let Err(e) = self.link_login(&l.pending, &l.user, &l.reference) {
                self.tell(Event::Toast(Toast::Error(e.to_string())));
            }
        }
    }

    /// End a sign-in as a connection does.
    #[doc(hidden)]
    pub fn sign_in_ended_for_test(&self, session: &str, worked: bool) {
        self.sign_in_ended(session, worked);
    }

    /// The login couldn't be read: say why, and show the question again.
    fn ask_again(&self, id: u64, why: String) {
        self.tell(Event::Toast(Toast::Error(why)));
        self.tell(Event::Ask(id));
    }

    /// Link the host a question is for to a login: it keeps the reference (never the value) and the user name.
    /// A host from a quick connection is kept first.
    pub fn link_login(&self, p: &Pending, user: &str, reference: &SecretRef) -> Result<Id> {
        self.source_allowed(reference)?;
        let id =
            p.host.as_deref().ok_or_else(|| Error::Invalid("this connection has no host to link".into()))?;
        let id = if self.store.get::<Host>(id)?.is_some() {
            id.to_string()
        } else {
            let h = self.host(id).ok_or_else(|| Error::NotFound("that host".into()))?;
            let label = if h.label.is_empty() { h.address } else { h.label };
            self.keep_session(&p.session, &label)?
        };
        let mut h = self.store.get::<Host>(&id)?.ok_or_else(|| Error::NotFound("that host".into()))?;
        if !user.trim().is_empty() {
            h.options.username = Some(user.trim().to_string());
        }
        h.options.password = Some(reference.clone());
        self.save_host(h)
    }
}
