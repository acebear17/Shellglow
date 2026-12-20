// SPDX-License-Identifier: GPL-3.0-only
//! Closing Shellglow while something would be lost. Every way out asks the same one question, about the same
//! things: the window's X, Quit in the tray and in the tray question, the lock screen, an update that restarts it
//! and an installer that has to replace it. What can lose work takes part through [`Activity`]: connected terminals,
//! panes whose own closing asks first (a remote desktop now, a document with unsaved changes through
//! `Content::closing` and `Content::dirty`), transfers, and files edited in a program of this computer.

use crate::content::Closing;
use crate::ui::{OTHER, Then, Ui};
use shellglow_core::live::State;
use shellglow_core::model::Id;
use shellglow_core::transfer::queue::JobState;
use std::rc::Rc;

/// What closing Shellglow now would end, and how many of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// Connected terminals, unless asking before closing a running one is turned off.
    pub terminals: usize,
    /// Connected remote desktops, unless their own question is turned off.
    pub desktops: usize,
    /// Other panes whose closing would lose something: a document with unsaved changes.
    pub documents: usize,
    /// Transfers going on or waiting their turn. Paused and interrupted ones lose nothing.
    pub transfers: usize,
    /// Of the transfers that are not over, those that can't go on after a restart: their server isn't saved, or
    /// policy keeps nothing. Closing loses them, paused or not.
    pub lost: usize,
    /// Files edited in a program of this computer whose last save isn't on their server yet.
    pub edits: usize,
    /// Hosts a snippet or script run is still going on, or waiting, on.
    pub runs: usize,
    /// Lua scripts that still run. Closing stops them.
    pub scripts: usize,
}

impl Activity {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    /// Only transfers, which end by themselves: closing can wait for them.
    pub fn can_wait(&self) -> bool {
        // One that can't be kept may be paused, and would be waited for forever.
        self.transfers > 0 && Self { transfers: 0, ..*self }.is_empty()
    }
    /// Each kind there is, by the words that name it, with how many, in the order the question says them.
    pub fn parts(&self) -> Vec<(&'static str, usize)> {
        [
            ("quit-terminals", self.terminals),
            ("quit-desktops", self.desktops),
            ("quit-documents", self.documents),
            ("quit-transfers", self.transfers),
            ("quit-transfers-lost", self.lost),
            ("quit-edits", self.edits),
            ("quit-runs", self.runs),
            ("quit-scripts", self.scripts),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .collect()
    }
}

/// Whether closing cuts short a transfer in this state. One that is over, paused or interrupted loses nothing:
/// the list keeps it, and it goes on from where it is the next time.
pub fn cut_short(state: JobState) -> bool {
    !state.is_over() && !matches!(state, JobState::Paused | JobState::Interrupted)
}

/// How the action of the toast shown while waiting to close starts.
const WAITING: &str = "while:quit";

impl Ui {
    /// What closing now would end.
    pub fn activity(&self) -> Activity {
        self.activity_with(true)
    }
    /// The same, with or without what is unsaved: the person may already have said what becomes of that.
    pub(crate) fn activity_with(&self, unsaved: bool) -> Activity {
        let mut a = Activity::default();
        if self.core.settings.bool("terminal.confirm_close_running") {
            a.terminals = self.core.sessions().iter().filter(|s| s.state() == State::Ready).count();
        }
        // Each pane says for itself whether closing it asks, and with that, what the person chose for it.
        a.scripts = self.scripts_running();
        for c in self.contents_open() {
            match c.closing(self) {
                Closing::Free => continue,
                Closing::Unsaved { .. } if !unsaved => continue,
                // A script that runs is counted as that, above.
                Closing::Ask { .. } if self.document(c.id()).is_some_and(|d| d.busy_script().is_some()) => {
                    continue;
                }
                Closing::Unsaved { .. } | Closing::Ask { .. } => {}
            }
            if c.kind() == crate::desk::KIND && !c.dirty() {
                a.desktops += 1;
            } else {
                a.documents += 1;
            }
        }
        let q = &self.core.transfers;
        let jobs = q.jobs();
        a.transfers = jobs.iter().filter(|j| cut_short(j.state)).count();
        // With keeping turned off none is kept; with it on, those whose places can't be found again (a host that
        // isn't saved). Until the queue's file is open, which is soon after the start, nothing is said to be lost.
        let keeping = q.policy().check(shellglow_core::transfer::policy::Operation::Persist).is_ok();
        if !keeping || q.has_store() {
            a.lost = jobs.iter().filter(|j| !j.state.is_over() && !(keeping && q.is_kept(j.id))).count();
        }
        a.edits = self.core.edits.count();
        // A run on many hosts, from the snippets page: those not done with it yet.
        if let Some(run) = self.state.borrow().snippets.run.as_ref().filter(|r| !r.is_over()) {
            let c = run.counts();
            a.runs = (c.active + c.queued).max(1);
        }
        a
    }
    /// Nothing open would be lost by closing now (or the person turned the question about it off).
    pub fn closing_loses_nothing(&self) -> bool {
        self.activity().is_empty()
    }
    /// Whether Quit would end the program now, asking nothing: nothing would be lost, or, while locked, Quit was
    /// chosen once already and the vault isn't being opened or written. The same rule as Quit in the tray.
    #[cfg_attr(
        not(any(target_os = "macos", test)),
        allow(dead_code, reason = "only macOS asks from outside")
    )]
    pub fn ends_unasked(&self) -> bool {
        self.closing_loses_nothing()
            || (self.is_locked() && self.quit_armed.get() && !self.api().get_lock_busy())
    }
    /// Every pane that isn't a terminal, in every window.
    pub(crate) fn content_panes(&self) -> Vec<Id> {
        self.contents_open().iter().map(|c| c.id().to_string()).collect()
    }
    /// What the lock screen says when leaving has to be asked for once more. Nobody can be asked behind the
    /// lock whether to save, so what isn't saved is named: asking again is choosing to lose it.
    pub fn quit_again_words(&self) -> String {
        match self.unsaved_in(&self.content_panes()).len() {
            0 => self.say("quit-again", "", ""),
            n => self.say("quit-again-unsaved", &n.to_string(), ""),
        }
    }
    /// The question's words: what would end, one line for each kind, and what becomes of it.
    pub fn quit_words(&self, a: &Activity) -> String {
        let mut lines = vec![self.say("quit-ends", "", "")];
        for (words, n) in a.parts() {
            lines.push(format!("•  {}", self.say(words, &n.to_string(), "")));
        }
        let mut after = Vec::new();
        // Only when some of them will be there next time.
        if a.transfers > a.lost {
            after.push(self.say("quit-transfers-after", "", ""));
        }
        if a.edits > 0 {
            after.push(self.say("quit-edits-after", "", ""));
        }
        if !after.is_empty() {
            lines.push(String::new());
            lines.push(after.join(" "));
        }
        lines.join("\n")
    }
    /// Whether the program may end now; asks first when something would be lost. However often the person
    /// tries meanwhile, it is asked once.
    pub fn may_quit(self: &Rc<Self>) -> bool {
        // Trying again takes the place of waiting: what is there now is asked about.
        self.stop_quit_wait();
        if self.activity().is_empty() || self.is_locked() {
            return true;
        }
        // What isn't saved is asked about first, by itself: it can be saved, which nothing else here can.
        // Saved or given up, the rest is asked about; a save that fails keeps Shellglow open.
        let panes: Vec<String> = self.contents_open().iter().map(|c| c.id().to_string()).collect();
        let unsaved = self.unsaved_in(&panes);
        if unsaved.is_empty() {
            return self.may_quit_rest();
        }
        let (title, ..) = self.unsaved_question(&unsaved);
        if self.is_asking(0, &title) {
            self.show_main();
            return false;
        }
        self.in_main(|| {
            self.ask_unsaved(&panes, |ui| {
                if ui.may_quit_rest() {
                    let _ = slint::quit_event_loop();
                }
            });
        });
        false
    }
    /// The same question about everything but what is unsaved, which was asked about before.
    fn may_quit_rest(self: &Rc<Self>) -> bool {
        let a = self.activity_with(false);
        if a.is_empty() {
            return true;
        }
        let title = self.say("quit-title", "", "");
        if self.is_asking(0, &title) {
            self.show_main();
            return false;
        }
        let text = self.quit_words(&a);
        let close = self.say("close", "", "");
        self.in_main(|| {
            let then: Then = Box::new(|ui, yes, other| {
                if yes {
                    let _ = slint::quit_event_loop();
                } else if other == OTHER {
                    ui.quit_when_done();
                }
            });
            if a.can_wait() {
                self.prompt_with_other(&title, &text, &close, &self.say("quit-wait", "", ""), then);
            } else {
                self.prompt(&title, &text, None, &close, true, then);
            }
        });
        false
    }
    /// Close once the transfers are done. Until then everything works as before; a toast says so and takes it
    /// back.
    pub fn quit_when_done(self: &Rc<Self>) {
        if !self.quit_waiting.replace(true) {
            self.toast_with(&self.say("quit-waiting", "", ""), 0, &self.say("quit-keep", "", ""), WAITING);
        }
        self.check_quit_wait();
    }
    /// Not waiting to close any more.
    pub fn stop_quit_wait(&self) {
        if !self.quit_waiting.replace(false) {
            return;
        }
        let shown: Vec<i32> =
            self.state.borrow().toasts.iter().filter(|t| t.4 == WAITING).map(|t| t.0).collect();
        for n in shown {
            self.close_toast(n);
        }
    }
    /// Whether a toast's action is the one that stops waiting to close.
    pub fn is_quit_wait(action: &str) -> bool {
        action == WAITING
    }
    /// While waiting to close: once no transfer is left, it closes, or, when something else would be lost by now,
    /// asks again. Never while locked: then it stays open.
    pub fn check_quit_wait(self: &Rc<Self>) {
        if !self.quit_waiting.get() {
            return;
        }
        let a = self.activity();
        if a.transfers > 0 {
            return;
        }
        self.stop_quit_wait();
        if a.is_empty() || (!self.is_locked() && self.may_quit()) {
            let _ = slint::quit_event_loop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_running_is_nothing_to_ask_about() {
        let a = Activity::default();
        assert!(a.is_empty());
        assert!(!a.can_wait());
        assert!(a.parts().is_empty());
    }

    #[test]
    fn each_kind_is_named_with_its_count_in_order() {
        let a = Activity {
            terminals: 2,
            desktops: 0,
            documents: 1,
            transfers: 3,
            lost: 0,
            edits: 4,
            runs: 5,
            scripts: 0,
        };
        assert!(!a.is_empty());
        assert_eq!(
            a.parts(),
            [
                ("quit-terminals", 2),
                ("quit-documents", 1),
                ("quit-transfers", 3),
                ("quit-edits", 4),
                ("quit-runs", 5)
            ]
        );
    }

    #[test]
    fn only_transfers_can_be_waited_for() {
        assert!(Activity { transfers: 1, ..Default::default() }.can_wait());
        assert!(Activity { transfers: 5, ..Default::default() }.can_wait());
        // A terminal never ends by itself, nor does a save that wasn't sent.
        assert!(!Activity { transfers: 1, terminals: 1, ..Default::default() }.can_wait());
        assert!(!Activity { transfers: 1, edits: 1, ..Default::default() }.can_wait());
        assert!(!Activity { edits: 1, ..Default::default() }.can_wait());
        assert!(!Activity { transfers: 1, runs: 1, ..Default::default() }.can_wait());
        assert!(!Activity { transfers: 1, lost: 1, ..Default::default() }.can_wait(), "it may never end");
        assert!(!Activity { lost: 1, ..Default::default() }.is_empty(), "closing loses it");
    }

    #[test]
    fn only_transfers_that_would_be_cut_short_count() {
        use JobState as S;
        for s in [
            S::Queued,
            S::Preparing,
            S::Running,
            S::Verifying,
            S::Finalising,
            S::AwaitingConflictResolution,
            S::AwaitingPolicyApproval,
            S::AwaitingAuthentication,
        ] {
            assert!(cut_short(s), "{s:?}");
        }
        for s in [S::Completed, S::Skipped, S::Failed, S::Cancelled, S::Paused, S::Interrupted] {
            assert!(!cut_short(s), "{s:?}");
        }
    }
}
