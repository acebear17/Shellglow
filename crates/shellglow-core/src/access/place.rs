// SPDX-License-Identifier: GPL-3.0-only
//! Where an AI program works, and who a terminal listens to (ADR 0021 R14 and R15). Where a call runs never
//! decides whether it may: that is settled before, by the same rules, wherever it ends up.

use crate::model::Id;
use serde::{Deserialize, Serialize};

/// Where a person wants AI programs to work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handling {
    /// No tab is opened for a command. How it was before there was a choice.
    #[default]
    Background,
    /// A tab of the program's own: what its commands print is shown there as it arrives.
    Dedicated,
    /// The person is asked each time, unless they said what to do for that program on that host.
    Ask,
}

impl Handling {
    pub const ALL: [Handling; 3] = [Self::Background, Self::Dedicated, Self::Ask];

    pub fn id(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Dedicated => "dedicated",
            Self::Ask => "ask",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|h| h.id() == id)
    }
}

/// Where one call works.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "session", rename_all = "snake_case")]
pub enum Place {
    /// Nothing is shown but the record.
    Background,
    /// The program's own tab: a live view of what a command prints, or a terminal of its own for a session.
    Dedicated,
    /// A terminal the person has open and picked for it, by its id.
    Shared(Id),
}

impl Place {
    /// The choice it stands for, when that can be kept for later. Picking a terminal never can: a person picks
    /// the terminal each time.
    pub fn lasting(&self) -> Option<Handling> {
        match self {
            Self::Background => Some(Handling::Background),
            Self::Dedicated => Some(Handling::Dedicated),
            Self::Shared(_) => None,
        }
    }
}

/// What a person said to do from now on for one program on one host, when asked where it should work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remembered {
    /// None: programs Shellglow can't tell apart, and only those.
    pub program: Option<String>,
    pub host: Id,
    /// Never [`Handling::Ask`].
    pub place: Handling,
}

/// A terminal a person may pick for a program, as the question shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub session: Id,
    pub title: String,
}

/// What a call needs a person to say about where it works.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PlaceQuestion {
    /// The places that are possible for this call, this program and under policy. Never empty.
    pub choices: Vec<Handling>,
    /// Terminals the person has open on that host that could be shared, when the call can use one.
    pub terminals: Vec<Candidate>,
    /// Whether the answer may be kept for this program on this host.
    pub can_remember: bool,
}

impl PlaceQuestion {
    /// Whether this place is one of those the question offers.
    pub fn offers(&self, place: &Place) -> bool {
        match place {
            Place::Shared(session) => self.terminals.iter().any(|t| t.session == *session),
            other => other.lasting().is_some_and(|h| self.choices.contains(&h)),
        }
    }
}

/// What a person answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub place: Place,
    /// Keep it for this program on this host. Ignored for a shared terminal.
    pub remember: bool,
}

/// Who a terminal listens to, as the gate needs to know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// The workspace keeps no track of it (a test double): nothing is held back on its account.
    Untracked,
    /// The person. `barred`: this program had it and the person took it back or stopped it, so the program gets
    /// it again only when the person shares it anew. `blocker`: why it can't be shared right now, if so.
    Person { barred: bool, blocker: Option<&'static str> },
    /// An AI program, by its id (None: one without a key). `own`: one it opened for itself, not one the person
    /// opened and shared with it.
    Program { id: Option<String>, own: bool },
}

/// A program a terminal is handed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// Its id (None: one without a key).
    pub id: Option<String>,
    /// The name people see.
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_named_and_a_picked_terminal_is_never_kept() {
        for h in Handling::ALL {
            assert_eq!(Handling::from_id(h.id()), Some(h));
        }
        assert_eq!(Handling::from_id("anywhere"), None);
        assert_eq!(Handling::default(), Handling::Background);
        assert_eq!(Place::Background.lasting(), Some(Handling::Background));
        assert_eq!(Place::Dedicated.lasting(), Some(Handling::Dedicated));
        assert_eq!(Place::Shared("s1".into()).lasting(), None);
        // Only what a question offered can be its answer.
        let q = PlaceQuestion {
            choices: vec![Handling::Dedicated],
            terminals: vec![Candidate { session: "s1".into(), title: "web".into() }],
            can_remember: true,
        };
        assert!(q.offers(&Place::Dedicated) && q.offers(&Place::Shared("s1".into())));
        assert!(!q.offers(&Place::Background) && !q.offers(&Place::Shared("s2".into())));
    }
}
