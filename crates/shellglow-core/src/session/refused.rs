// SPDX-License-Identifier: GPL-3.0-only
//! What is said when a server lets nobody in: what was really tried, what the server allows, and what to do
//! about it. A session's end is kept as text, so it is made of whole sentences known beforehand, which
//! [`translated`] finds again.

use crate::{Error, words};
use std::fmt;

const WHO: &str = "{} didn't accept the sign-in for {}.";
const BETWEEN: &str = " didn't accept the sign-in for ";

const KEY: &str = "Your SSH key didn't work.";
const AGENT: &str = "The keys in your SSH agent didn't work.";
const BOTH: &str = "Your SSH key and the keys in your SSH agent didn't work.";
const ONLY_KEY: &str = "Your SSH key didn't work, and the server doesn't allow passwords.";
const ONLY_AGENT: &str = "The keys in your SSH agent didn't work, and the server doesn't allow passwords.";
const ONLY_BOTH: &str =
    "Your SSH key and the keys in your SSH agent didn't work, and the server doesn't allow passwords.";
const LOCKED: &str = "Your SSH key wasn't unlocked, so it wasn't tried.";
const NO_PASSWORDS: &str = "The server doesn't allow passwords.";
const NO_KEY: &str = "There was no SSH key to try, and the server doesn't allow passwords.";
const NO_WAY: &str = "It offers no way to sign in that Shellglow could use.";
const PASSWORD: &str = "The password didn't work.";
const QUESTIONS: &str = "The answers to the server's questions didn't work.";
const PARTLY: &str = "The server accepted part of the sign-in, but asks for more.";

const CHECK_KEY: &str = "Check the username, or add your key to the server.";
const CHECK_PASSWORD: &str = "Check the username and password.";
const CHECK_ANSWERS: &str = "Check the username and your answers.";
const UNLOCK: &str = "Connect again and enter its passphrase.";
const CHOOSE: &str = "Choose a key for this host.";

/// Every sentence that can follow who was refused.
const SENTENCES: [&str; 18] = [
    KEY,
    AGENT,
    BOTH,
    ONLY_KEY,
    ONLY_AGENT,
    ONLY_BOTH,
    LOCKED,
    NO_PASSWORDS,
    NO_KEY,
    NO_WAY,
    PASSWORD,
    QUESTIONS,
    PARTLY,
    CHECK_KEY,
    CHECK_PASSWORD,
    CHECK_ANSWERS,
    UNLOCK,
    CHOOSE,
];

/// A sign-in the server refused.
#[derive(Clone, Debug, Default)]
pub(crate) struct Refused {
    pub host: String,
    pub user: String,
    /// The host's own key was refused.
    pub key: bool,
    /// The host's own key stayed locked, so the server never saw it.
    pub locked: bool,
    /// A key of the agent was refused.
    pub agent: bool,
    pub password: bool,
    /// Answers to the server's own questions were refused.
    pub questions: bool,
    /// The server took one of them, and wants another as well.
    pub partly: bool,
    /// The server allows keys.
    pub allows_keys: bool,
    /// The server allows a password, or questions that may ask for one.
    pub allows_passwords: bool,
}

impl Refused {
    /// A refused name and password.
    pub fn password(user: &str, host: &str) -> Self {
        Self { host: host.into(), user: user.into(), password: true, ..Self::default() }
    }

    fn sentences(&self) -> Vec<&'static str> {
        let typed = self.password || self.questions;
        let no_passwords = !self.allows_passwords && !typed && !self.partly;
        let mut said = Vec::new();
        if self.locked {
            said.push(LOCKED);
        }
        match (self.key, self.agent) {
            (true, true) => said.push(if no_passwords { ONLY_BOTH } else { BOTH }),
            (true, false) => said.push(if no_passwords { ONLY_KEY } else { KEY }),
            (false, true) => said.push(if no_passwords { ONLY_AGENT } else { AGENT }),
            (false, false) if typed || self.partly => {}
            (false, false) if !no_passwords || !self.allows_keys => {
                said.push(NO_WAY);
                return said;
            }
            (false, false) => said.push(if self.locked { NO_PASSWORDS } else { NO_KEY }),
        }
        if self.partly {
            said.push(PARTLY);
        }
        if self.password {
            said.push(PASSWORD);
        }
        if self.questions {
            said.push(QUESTIONS);
        }
        if self.password {
            said.push(CHECK_PASSWORD);
        } else if self.questions {
            said.push(CHECK_ANSWERS);
        } else if self.partly {
            // What else it wants isn't something to check.
        } else if self.key || self.agent {
            said.push(CHECK_KEY);
        } else {
            said.push(if self.locked { UNLOCK } else { CHOOSE });
        }
        said
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{BETWEEN}{}.", self.host, self.user)?;
        self.sentences().iter().try_for_each(|s| write!(f, " {s}"))
    }
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        Error::Auth(r.to_string())
    }
}

/// The words of a refused sign-in in the language in use; `None` for any other text.
pub fn translated(text: &str) -> Option<String> {
    let mut rest = text;
    let mut said = Vec::new();
    while let Some((before, s)) =
        SENTENCES.iter().find_map(|s| Some((rest.strip_suffix(s)?.strip_suffix(' ')?, *s)))
    {
        rest = before;
        said.push(words::say(s));
    }
    let (host, user) = rest.strip_suffix('.')?.split_once(BETWEEN)?;
    said.push(words::fill(WHO, &[host, user]));
    said.reverse();
    Some(said.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused() -> Refused {
        Refused { host: "web1".into(), user: "ana".into(), allows_keys: true, ..Refused::default() }
    }

    #[test]
    fn a_refusal_says_what_was_tried_and_what_to_do() {
        for (r, said) in [
            (
                Refused { key: true, agent: true, ..refused() },
                "Your SSH key and the keys in your SSH agent didn't work, and the server doesn't allow passwords. Check the username, or add your key to the server.",
            ),
            (
                Refused { key: true, password: true, allows_passwords: true, ..refused() },
                "Your SSH key didn't work. The password didn't work. Check the username and password.",
            ),
            (
                Refused { questions: true, allows_passwords: true, ..refused() },
                "The answers to the server's questions didn't work. Check the username and your answers.",
            ),
            (
                Refused { locked: true, ..refused() },
                "Your SSH key wasn't unlocked, so it wasn't tried. The server doesn't allow passwords. Connect again and enter its passphrase.",
            ),
            (
                refused(),
                "There was no SSH key to try, and the server doesn't allow passwords. Choose a key for this host.",
            ),
            (
                Refused { allows_keys: false, ..refused() },
                "It offers no way to sign in that Shellglow could use.",
            ),
            // A key the server took isn't said to have failed.
            (Refused { partly: true, ..refused() }, PARTLY),
        ] {
            assert_eq!(r.to_string(), format!("web1 didn't accept the sign-in for ana. {said}"));
        }
    }

    /// However it comes out, its text is recognised and leaves nothing untranslated.
    #[test]
    fn every_refusal_is_found_again() {
        for bits in 0..256_u32 {
            let on = |n: u32| bits & (1 << n) != 0;
            let r = Refused {
                host: "fe80::1".into(),
                user: "DOMAIN\\ana.b".into(),
                key: on(0),
                locked: on(1),
                agent: on(2),
                password: on(3),
                questions: on(4),
                partly: on(5),
                allows_keys: on(6),
                allows_passwords: on(7),
            };
            assert_eq!(translated(&r.to_string()), Some(r.to_string()), "{r:?}");
            for s in r.sentences() {
                assert!(SENTENCES.contains(&s), "{s}");
            }
        }
        assert_eq!(translated("web1 keeps asking"), None);
        assert_eq!(translated("that password isn't right"), None);
    }

    #[test]
    fn every_sentence_is_in_every_language() {
        for po in [
            include_str!("../../../../i18n/de/LC_MESSAGES/shellglow-ui.po"),
            include_str!("../../../../i18n/fr/LC_MESSAGES/shellglow-ui.po"),
            include_str!("../../../../i18n/pt_PT/LC_MESSAGES/shellglow-ui.po"),
        ] {
            let po = po.replace("\r\n", "\n");
            for s in SENTENCES.iter().chain([&WHO]) {
                let entry = format!("msgctxt \"PlainWords\"\nmsgid \"{s}\"\nmsgstr \"");
                let (_, rest) = po.split_once(&entry).unwrap_or_else(|| panic!("not translated: {s}"));
                assert!(!rest.starts_with('"'), "{s}");
            }
        }
    }
}
