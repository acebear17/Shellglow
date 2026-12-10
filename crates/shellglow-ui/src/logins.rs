// SPDX-License-Identifier: GPL-3.0-only
//! Logins kept in password managers, offered where a host signs in and in the host editor (ADR 0025).
//! Only their names cross into the window; a password is read by the engine, off this thread, and never
//! put in a field.

use crate::pages::MANAGERS;
use crate::ui::{Ui, big, strings};
use shellglow_core::engine::Pending;
use shellglow_core::secrets::Login;
use shellglow_core::secrets::logins::shown;
use std::rc::Rc;

/// Most logins listed when searching by name.
const MOST_FOUND: usize = 50;

/// The logins found for the host being edited, and what they were found for.
#[derive(Clone, Debug, Default)]
pub struct FormLogins {
    /// The address, user and port they were found for: once any of them changes, they are looked for again.
    pub key: (String, String, u16),
    /// Those kept for that address.
    pub here: Vec<Login>,
    /// Every one, for searching by name.
    pub all: Vec<Login>,
}

impl Ui {
    /// "From Passbolt: web-01 (deploy)".
    fn login_words(&self, login: &Login) -> String {
        let name = MANAGERS.iter().find(|m| m.1 == login.provider).map_or(login.provider, |m| m.2);
        self.say("login-from", name, &shown(login))
    }

    /// Put the logins found for a question in its dialog; what was chosen stays while they are the same.
    pub(crate) fn show_logins(&self, p: &Pending) {
        let a = self.api();
        // KeePassXC locked: it couldn't say what it keeps for this host, which is said quietly (ADR 0031).
        let note = if p.locked.contains(&"keepassxc") {
            self.say("kpxc-locked-logins", "", "")
        } else {
            String::new()
        };
        if a.get_ask_logins_note() != note.as_str() {
            a.set_ask_logins_note(note.into());
        }
        if self.state.borrow().ask_logins == p.logins
            && a.get_ask().id == crate::ui::small(p.id).unwrap_or(-1)
        {
            return;
        }
        // Linked already (and asked again, as the password didn't work): nothing is put first.
        let linked = p.host.as_deref().and_then(|h| self.core.host(h)).is_some_and(|h| {
            h.options
                .password
                .as_ref()
                .is_some_and(|r| shellglow_core::secrets::provider_of(r).is_some_and(|id| id != "vault"))
        });
        a.set_ask_logins(strings(p.logins.iter().map(|l| self.login_words(l))));
        a.set_ask_login_first(p.logins.len() == 1 && !linked);
        a.set_ask_can_link(!p.logins.is_empty() && self.core.linkable(p));
        a.set_ask_link(false);
        self.state.borrow_mut().ask_logins.clone_from(&p.logins);
    }

    /// Sign in with a login offered: its password comes from the manager, straight to the connection.
    pub fn ask_use_login(self: &Rc<Self>, id: i32, i: i32) {
        let a = self.api();
        let Some(login) = self.state.borrow().ask_logins.get(i.max(0) as usize).cloned() else { return };
        let typed: String = a.get_ask_name().into();
        let user = login.username.clone().unwrap_or(typed);
        if user.trim().is_empty() {
            return self.toast(&self.say("login-needs-user", "", ""), 1);
        }
        let Some(question) = big(id) else { return };
        let link = a.get_ask_can_link() && a.get_ask_link();
        match self.core.answer_with_login(question, &user, &login.reference, link) {
            Ok(()) => {
                // What was typed goes, as with any answer; the dialog closes until the engine asks again.
                self.state.borrow_mut().ask.clear();
                self.state.borrow_mut().ask_logins.clear();
                a.set_asking(false);
                a.set_ask(Default::default());
                a.set_ask_name("".into());
                a.set_ask_logins(strings(Vec::<String>::new()));
                a.set_ask_logins_note("".into());
                a.set_ask_link(false);
                if link {
                    self.toast(&self.say("login-linked", &login.label, ""), 0);
                }
            }
            Err(e) => self.toast_error(&e),
        }
    }

    /// Find logins for the host being edited: those for its address, or every one whose name holds `words`.
    pub fn form_find_logins(self: &Rc<Self>, words: &str) {
        let a = self.api();
        a.set_form_logins_open(true);
        let f = a.get_form();
        let protocol = shellglow_core::model::Protocol::ALL.get(f.protocol.max(0) as usize).copied();
        let port = f.port.trim().parse::<u16>().ok().or(protocol.map(|p| p.default_port())).unwrap_or(22);
        let key = (f.address.trim().to_string(), f.username.trim().to_string(), port);
        let same = self.state.borrow().form_logins.as_ref().map(|found| found.key == key);
        match same {
            Some(true) => return self.form_show_logins(words),
            // Found for another address, user or port.
            Some(false) => {
                let mut st = self.state.borrow_mut();
                st.form_logins = None;
                st.form_logins_shown.clear();
                drop(st);
                a.set_form_logins(strings(Vec::<String>::new()));
            }
            None => {}
        }
        a.set_form_logins_note(self.say("logins-looking", "", "").into());
        let (address, user) = (key.0.clone(), key.1.clone());
        let core = self.core.clone();
        let words = words.to_string();
        // Each lookup has its own turn: one that answers after a later one began is not shown.
        let turn = {
            let mut st = self.state.borrow_mut();
            st.logins_turn = st.logins_turn.wrapping_add(1);
            st.logins_turn
        };
        self.spawn(
            async move {
                let all = core.logins().await;
                let here = core.logins_for(&address, port, &user).await;
                FormLogins { key, here, all }
            },
            move |ui, found| ui.form_logins_found(turn, found, &words),
        );
    }

    /// The logins a lookup found, shown unless they were forgotten meanwhile (Shellglow locked, or another form
    /// was put in the sheet) or another lookup began since.
    pub(crate) fn form_logins_found(&self, turn: i32, found: FormLogins, words: &str) {
        if self.state.borrow().logins_turn != turn {
            return;
        }
        self.state.borrow_mut().form_logins = Some(found);
        self.form_show_logins(words);
    }

    fn form_show_logins(&self, words: &str) {
        let a = self.api();
        let FormLogins { here, all, .. } = self.state.borrow().form_logins.clone().unwrap_or_default();
        let words = words.trim().to_lowercase();
        let (shown, note) = if words.is_empty() {
            let note = if all.is_empty() {
                "logins-none"
            } else if here.is_empty() {
                "logins-none-here"
            } else {
                "logins-here"
            };
            (here, note)
        } else {
            let found: Vec<Login> = all
                .into_iter()
                .filter(|l| l.label.to_lowercase().contains(&words))
                .take(MOST_FOUND)
                .collect();
            let note = if found.is_empty() { "logins-no-name" } else { "" };
            (found, note)
        };
        a.set_form_logins(strings(shown.iter().map(|l| self.login_words(l))));
        a.set_form_logins_note(if note.is_empty() { "".into() } else { self.say(note, "", "").into() });
        self.state.borrow_mut().form_logins_shown = shown;
    }

    /// Use a login for the host being edited: it keeps the login's reference once saved, never its password.
    pub fn form_use_login(&self, i: i32) {
        let a = self.api();
        let Some(login) = self.state.borrow().form_logins_shown.get(i.max(0) as usize).cloned() else {
            return;
        };
        let mut f = a.get_form();
        f.secret_ref = login.reference.to_string().into();
        f.password = "".into();
        if let Some(user) = &login.username
            && f.username.trim().is_empty()
        {
            f.username = user.as_str().into();
        }
        a.set_form(f);
        a.set_form_logins_open(false);
        self.toast(&self.say("login-chosen", &login.label, ""), 0);
    }

    /// The host editor's logins are forgotten with the form they were found for.
    pub(crate) fn forget_form_logins(&self) {
        let a = self.api();
        a.set_form_logins_open(false);
        a.set_form_logins(strings(Vec::<String>::new()));
        a.set_form_logins_note("".into());
        let mut st = self.state.borrow_mut();
        st.form_logins = None;
        st.form_logins_shown.clear();
        st.logins_turn = st.logins_turn.wrapping_add(1);
    }
}
