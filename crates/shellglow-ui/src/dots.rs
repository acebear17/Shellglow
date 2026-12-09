// SPDX-License-Identifier: GPL-3.0-only
//! The marks on tabs and host cards, from one place: a session's dot, a host's dot from its sessions, and
//! whether a host answers (ADR 0028).

use shellglow_core::live::State;
use shellglow_core::online::{Reach, Seen};

/// A session's dot, as tabs and host cards draw it: 0 connecting, 1 ready, 2 retrying, 3 ended.
#[must_use]
pub fn number(s: &State) -> i32 {
    match s {
        State::Connecting(_) => 0,
        State::Ready => 1,
        State::Retrying(_) => 2,
        State::Ended(_) => 3,
    }
}

/// A host's dot from its sessions' states: -1 with none. One that works wins, then one still trying, then
/// one connecting; a host whose every session failed or dropped shows the same red dot as their tabs.
#[must_use]
pub fn host_dot(states: impl IntoIterator<Item = State>) -> i32 {
    let rank = |n: i32| match n {
        1 => 4,
        2 => 3,
        0 => 2,
        _ => 1,
    };
    states.into_iter().map(|s| number(&s)).max_by_key(|n| rank(*n)).unwrap_or(-1)
}

/// Whether a host answers, as host cards draw it: 0 unknown, 1 online, 2 offline.
#[must_use]
pub fn reach_number(seen: Option<Seen>) -> i32 {
    match seen.map(|s| s.reach) {
        Some(Reach::Online) => 1,
        Some(Reach::Offline) => 2,
        Some(Reach::Unknown) | None => 0,
    }
}

/// Whether a host on this computer can be opened, the same way: 1 its program is there (online), 2 it isn't.
#[must_use]
pub fn local_number(reach: Reach) -> i32 {
    match reach {
        Reach::Online => 1,
        Reach::Offline => 2,
        Reach::Unknown => 0,
    }
}

/// Whether a host card shows, with "Hide offline" on or off.
#[must_use]
pub fn shown(reach: i32, hide_offline: bool) -> bool {
    !(hide_offline && reach == 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellglow_core::online::Found;

    #[test]
    fn a_host_s_dot_follows_its_sessions() {
        assert_eq!(host_dot([]), -1);
        assert_eq!(host_dot([State::Ended("refused".into())]), 3, "failed to connect: red, like its tab");
        assert_eq!(host_dot([State::Connecting(String::new())]), 0);
        assert_eq!(host_dot([State::Retrying(5)]), 2);
        assert_eq!(host_dot([State::Ended(String::new()), State::Ready]), 1, "one that works wins");
        assert_eq!(host_dot([State::Ended(String::new()), State::Connecting(String::new())]), 0);
        assert_eq!(host_dot([State::Connecting(String::new()), State::Retrying(1)]), 2);
    }

    #[test]
    fn offline_hosts_hide_only_when_asked() {
        let seen = |reach| Some(Seen { reach, last: Some((Found::Silent, 0)), doubt: true });
        assert_eq!(reach_number(None), 0);
        assert_eq!(reach_number(seen(Reach::Unknown)), 0);
        assert_eq!(reach_number(seen(Reach::Online)), 1);
        assert_eq!(reach_number(seen(Reach::Offline)), 2);
        assert!(shown(2, false));
        assert!(!shown(2, true));
        assert!(shown(1, true) && shown(0, true), "unknown is never hidden");
        assert_eq!((local_number(Reach::Online), local_number(Reach::Offline)), (1, 2));
        assert_eq!(local_number(Reach::Unknown), 0);
    }
}
