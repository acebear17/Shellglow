// SPDX-License-Identifier: GPL-3.0-only
//! How far an AI program goes on its own (ADR 0021 R12). A profile never gives what the rules don't: it is one
//! more limit on top of them, and the strictest of everything that applies is what counts.

use super::permissions::Mode;
use crate::model::Id;
use serde::{Deserialize, Serialize};

/// The three profiles, from the one that asks most to the one that asks least.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    /// Every change is asked about.
    #[default]
    Assisted,
    /// What a person already said yes to goes ahead: a command allowed for good, or a tool allowed on a host for
    /// the session. Anything else is asked about.
    Semi,
    /// Whatever the rules allow goes ahead, within the limits of [`super::guard::Limits`].
    Full,
}

impl Autonomy {
    pub const ALL: [Autonomy; 3] = [Self::Assisted, Self::Semi, Self::Full];

    pub fn id(self) -> &'static str {
        match self {
            Self::Assisted => "assisted",
            Self::Semi => "semi",
            Self::Full => "full",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    /// The most a rule's mode counts for under this profile. A rule that says less still says less.
    pub fn most(self) -> Mode {
        match self {
            Self::Assisted => Mode::Ask,
            Self::Semi => Mode::AskOnce,
            Self::Full => Mode::Allow,
        }
    }

    /// Whether a yes given before (for the session, or for good) answers the question again.
    pub fn reuses_a_yes(self) -> bool {
        self >= Self::Semi
    }
}

/// A profile a person raised for a while: one program, on one host. Kept in memory only, so quitting ends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Elevation {
    pub id: Id,
    /// None: programs Shellglow can't tell apart, and only those.
    pub program: Option<String>,
    pub host: Id,
    pub level: Autonomy,
    /// Seconds since 1970.
    pub made_at: i64,
    /// Seconds since 1970. From this moment it counts for nothing.
    pub until: i64,
    /// What the host was called when it was raised, for the record.
    pub named: Option<String>,
}

impl Elevation {
    pub fn live(&self, now: i64) -> bool {
        now >= self.made_at && now < self.until
    }

    pub(crate) fn fits(&self, program: Option<&str>, host: &str, now: i64) -> bool {
        self.live(now) && self.program.as_deref() == program && self.host == host
    }
}

/// What set the profile that counts for a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Source {
    /// The person's own choice in the settings.
    Chosen,
    /// A rule for this host, its group or this program holds it lower (the rule's id).
    Rule(Id),
    /// The organisation allows no more.
    Organisation,
    /// Raised for a while (the elevation's id).
    Raised(Id),
    /// No profile was ever chosen, and nothing else limits it: the rules count as they did before profiles
    /// existed.
    AsBefore,
}

/// The profile that counts for one program on one host, and why it is that one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Effective {
    /// None: nothing limits how far the rules go (see [`Source::AsBefore`]).
    pub level: Option<Autonomy>,
    pub source: Source,
    /// What the person chose, when they did.
    pub chosen: Option<Autonomy>,
    /// When a raised profile ends (seconds since 1970).
    pub until: Option<i64>,
}

impl Effective {
    /// The most a rule's mode counts for.
    pub fn most(&self) -> Mode {
        self.level.map_or(Mode::Allow, Autonomy::most)
    }

    pub fn reuses_a_yes(&self) -> bool {
        self.level.is_none_or(Autonomy::reuses_a_yes)
    }
}

/// What a kind of tool comes to for one program on one host, before anything about a single call is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outlook {
    /// Not shared, or refused.
    Refused,
    /// Asked about every time.
    Asks,
    /// Asked about once, then that tool goes ahead on that host until its session closes.
    AsksOnce,
    /// Goes ahead without asking.
    Alone,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_ordered_and_named() {
        assert!(Autonomy::Assisted < Autonomy::Semi && Autonomy::Semi < Autonomy::Full);
        for a in Autonomy::ALL {
            assert_eq!(Autonomy::from_id(a.id()), Some(a));
        }
        assert_eq!(Autonomy::from_id("unrestricted"), None);
        assert_eq!(Autonomy::default(), Autonomy::Assisted);
    }

    #[test]
    fn a_profile_caps_the_mode_and_only_two_reuse_a_yes() {
        assert_eq!(Autonomy::Assisted.most(), Mode::Ask);
        assert_eq!(Autonomy::Semi.most(), Mode::AskOnce);
        assert_eq!(Autonomy::Full.most(), Mode::Allow);
        assert!(!Autonomy::Assisted.reuses_a_yes());
        assert!(Autonomy::Semi.reuses_a_yes() && Autonomy::Full.reuses_a_yes());
    }

    #[test]
    fn a_raised_profile_is_for_one_program_on_one_host_for_a_while() {
        let e = Elevation {
            id: "e".into(),
            program: Some("claude".into()),
            host: "web".into(),
            level: Autonomy::Full,
            made_at: 100,
            until: 200,
            named: None,
        };
        assert!(e.fits(Some("claude"), "web", 100) && e.fits(Some("claude"), "web", 199));
        assert!(!e.fits(Some("claude"), "web", 200), "it ends at the moment it says");
        assert!(!e.fits(Some("claude"), "web", 99), "a clock set back opens nothing");
        assert!(!e.fits(Some("codex"), "web", 150) && !e.fits(None, "web", 150));
        assert!(!e.fits(Some("claude"), "db", 150));
    }
}
