// SPDX-License-Identifier: GPL-3.0-only
//! New versions in the window: the button in the title bar, the window that tells what changed, the download's
//! progress and the About page's "Check for updates". What happens is the core's.

use crate::UpdateLine;
use crate::ui::{Ui, model};
use shellglow_core::engine::{UpdateStep, UpdateView};
use shellglow_core::update::{InstallerSaid, LineKind, Runtime};
use slint::Model as _;
use std::rc::Rc;

/// How the action of the message starts that an update needs Microsoft's C++ runtime; the processor it is for follows.
const RUNTIME: &str = "runtime:";

fn runtime_action(runtime: Runtime) -> String {
    format!("{RUNTIME}{}", runtime.name())
}

/// The runtime a message's action offers, when it is that one.
pub(crate) fn runtime_offered(action: &str) -> Option<Runtime> {
    Runtime::named(action.strip_prefix(RUNTIME)?)
}

/// The release notes as the window lists them.
fn notes(view: &UpdateView) -> Vec<UpdateLine> {
    view.notes
        .iter()
        .map(|l| UpdateLine {
            kind: match l.kind {
                LineKind::Heading => 1,
                LineKind::Point => 2,
                LineKind::Gap => 3,
                LineKind::Text => 0,
            },
            text: l.text.clone().into(),
        })
        .collect()
}

/// Megabytes with one decimal, as the progress shows them.
fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

impl Ui {
    /// The update window, opened by itself for an update ready to install. Not over something being typed
    /// in: then it waits (its button in the title bar shows it is ready), and is tried again at each beat.
    pub(crate) fn offer_update(&self) {
        if self.api().get_update_open() {
            return;
        }
        if self.busy_typing() {
            let told = {
                let mut st = self.state.borrow_mut();
                st.update_waiting = true;
                std::mem::replace(&mut st.update_told, true)
            };
            if !told {
                self.toast(&self.say("update-after", "", ""), 0);
            }
            return;
        }
        self.state.borrow_mut().update_told = false;
        // Brought forward only when the person is already in the main window: never over another window or
        // program being typed in, which would take the keyboard from it.
        if self.focused_win.get() == Some(0) {
            self.show_main();
        }
        self.api().set_update_open(true);
    }

    /// Shows what the core knows about updates.
    pub fn refresh_update(self: &Rc<Self>) {
        self.state.borrow_mut().update_waiting = false;
        let view = self.core.update_view();
        if let Some(said) = view.notice {
            // What the Windows installer answered to an attempt that was made before; told once.
            self.core.forget_update_notice();
            match said {
                InstallerSaid::Restart => self.toast(&self.say("update-restart", "", ""), 1),
                InstallerSaid::Busy => self.toast(&self.say("update-busy", "", ""), 1),
                InstallerSaid::Runtime { major, minor, runtime } => {
                    let text = self.say("update-runtime", &format!("{major}.{minor}"), "");
                    self.toast_with(&text, 2, &self.say("download", "", ""), &runtime_action(runtime));
                }
                InstallerSaid::Failed(code) => {
                    self.toast(&self.say("update-failed", &code.to_string(), ""), 2)
                }
            }
        }
        if !matches!(view.step, UpdateStep::Ready(_) | UpdateStep::Installing | UpdateStep::Close) {
            // Agreeing to close sessions held for that one install only.
            self.api().set_update_agreed(false);
            self.state.borrow_mut().update_gave_up.clear();
        }
        if view.step != UpdateStep::Close {
            // Nothing was installed, or not yet: the next time closes the window again.
            self.api().set_update_closing(false);
        }
        if view.step == UpdateStep::Close {
            if self.api().get_update_closing() {
                return;
            }
            self.api().set_update_closing(true);
            // On Windows the installer waits for this copy to be gone. On Linux it has already installed: with
            // sessions opened meanwhile, they aren't closed under the person; Shellglow opens as the new
            // version once they close it.
            if cfg!(windows) || self.closing_loses_nothing() || self.api().get_update_agreed() {
                // What was typed and never saved is lost only to someone who said so. Agreeing to install
                // asked about what wasn't saved then; what was typed in another document since is asked
                // about now. Cancelled, or behind the lock where nobody is asked, Shellglow stays open: the
                // update is done with once the person closes it.
                let panes = self.update_still_asks();
                self.state.borrow_mut().update_gave_up.clear();
                if !self.unsaved_in(&panes).is_empty() {
                    // The question is the window's own, and would be under the update's steps.
                    self.api().set_update_open(false);
                }
                self.ask_unsaved(&panes, |ui| {
                    if let Err(e) = shellglow_core::engine::reopen_after_update() {
                        ui.toast_error(&e);
                    }
                    let _ = slint::quit_event_loop();
                });
            } else {
                self.core.update_installed();
                self.api().set_update_open(false);
                self.toast(&self.say("update-installed", &view.version, ""), 0);
                self.show_update(&self.core.update_view());
                self.show_question();
            }
            return;
        }
        if matches!(view.step, UpdateStep::Ready(_)) && !self.is_locked() {
            // Downloaded and checked. Installing closes Shellglow: with nothing open to lose it goes ahead;
            // otherwise the update window asks (in front when the person is in the main window, else waiting there,
            // its title bar button showing it). A locked window waits for the PIN.
            // Not while something is being typed in, which closing would lose (and on Linux, the system's
            // password dialog would take what is typed next).
            if self.closing_loses_nothing() && !self.busy_typing() {
                self.core.install_ready();
                return self.show_update(&self.core.update_view());
            }
            self.offer_update();
        }
        if let UpdateStep::Failed(why) = &view.step
            && self.api().get_update_step() != 6
            && !self.api().get_update_open()
        {
            // Nobody is looking at the update window: say it where it will be seen.
            self.toast(&self.say("fail", why, ""), 2);
        }
        self.show_update(&view);
    }

    pub(crate) fn show_update(&self, view: &UpdateView) {
        let a = self.api();
        a.set_update_allowed(view.allowed);
        a.set_update_managed(view.managed);
        a.set_update_current(view.current.clone().into());
        // The notes change only with the version; progress shouldn't rebuild them.
        let fresh = a.get_update_version().as_str() != view.version || a.get_update_notes().row_count() == 0;
        a.set_update_version(view.version.clone().into());
        a.set_update_pill(view.pill);
        a.set_update_file(view.file.clone().into());
        a.set_update_can_install(view.can_install);
        a.set_update_unsigned(view.unsigned);
        a.set_update_no_prompt(view.no_prompt);
        a.set_update_drag(view.drag);
        a.set_update_installing(view.installing);
        if fresh {
            a.set_update_notes(model(notes(view)));
        }
        let (step, note) = match &view.step {
            UpdateStep::Idle => (0, String::new()),
            UpdateStep::Checking => (1, String::new()),
            UpdateStep::Newest => (2, String::new()),
            UpdateStep::Downloading { done, total } => {
                a.set_update_done(megabytes(*done).into());
                a.set_update_total(megabytes(*total).into());
                a.set_update_progress(if *total == 0 { 0.0 } else { (*done as f64 / *total as f64) as f32 });
                (3, String::new())
            }
            UpdateStep::Saved(path) => (4, path.display().to_string()),
            UpdateStep::Installing => (5, String::new()),
            // Installed (Linux) or handed over (Windows): told once, by refresh_update.
            UpdateStep::Close => (8, String::new()),
            UpdateStep::Installed => (9, String::new()),
            UpdateStep::Ready(_) => (7, String::new()),
            UpdateStep::Failed(why) => (6, why.clone()),
        };
        a.set_update_step(step);
        a.set_update_note(note.into());
    }

    /// The person wants to see the offer.
    pub fn update_show(self: &Rc<Self>) {
        self.refresh_update();
        self.api().set_update_open(true);
    }

    pub fn update_check(self: &Rc<Self>) {
        self.core.check_updates(true);
        self.refresh_update();
    }

    /// The panes whose unsaved changes the person hasn't said to lose: all of them, but those given up when
    /// installing was agreed to and not touched since. What was typed into one of those afterwards was never
    /// asked about.
    pub(crate) fn update_still_asks(&self) -> Vec<shellglow_core::model::Id> {
        let gave_up = self.state.borrow().update_gave_up.clone();
        let same = |pane: &shellglow_core::model::Id| {
            let now = self.content(pane).map(|c| c.revision(self));
            gave_up.iter().any(|(id, then)| id == pane && Some(*then) == now)
        };
        self.content_panes().into_iter().filter(|p| !same(p)).collect()
    }

    /// The person chose, in the update window, to close what is open and install.
    pub fn update_install_now(self: &Rc<Self>) {
        let panes = self.content_panes();
        let open = self.api().get_update_open();
        if !self.unsaved_in(&panes).is_empty() {
            // The question about what isn't saved is the window's own: the update's steps aside for it.
            self.api().set_update_open(false);
        }
        self.ask_unsaved(&panes.clone(), move |ui| {
            // What the person chose not to save is theirs to lose: it isn't asked about a second time.
            let gave_up = ui
                .unsaved_in(&panes)
                .into_iter()
                .filter_map(|u| ui.content(&u.id).map(|c| (u.id, c.revision(ui))))
                .collect();
            ui.api().set_update_open(open);
            // The person agreed to close the open sessions; that holds when the install is done.
            ui.api().set_update_agreed(true);
            ui.core.install_ready();
            ui.refresh_update();
            ui.state.borrow_mut().update_gave_up = gave_up;
        });
    }

    /// The person chose to keep working; the update waits for another time.
    pub fn update_hold(self: &Rc<Self>) {
        self.core.hold_update();
        self.api().set_update_open(false);
        self.refresh_update();
        self.show_question();
    }

    pub fn update_download(self: &Rc<Self>, install: bool) {
        self.core.download_update(install);
        self.refresh_update();
    }

    pub fn update_skip(self: &Rc<Self>) {
        if let Err(e) = self.core.skip_update() {
            self.toast_error(&e);
        }
        self.api().set_update_open(false);
        self.refresh_update();
        self.show_question();
    }

    pub fn update_later(self: &Rc<Self>) {
        if let Err(e) = self.core.update_later() {
            self.toast_error(&e);
        }
        self.api().set_update_open(false);
        self.refresh_update();
        self.show_question();
    }

    /// The window was closed. A download goes on; what had ended is forgotten.
    pub fn update_close(self: &Rc<Self>) {
        self.api().set_update_open(false);
        // Closing the question about installing means not now.
        self.core.hold_update();
        self.core.forget_update_step();
        self.refresh_update();
        self.show_question();
    }

    /// Shows the downloaded file in its folder.
    pub fn update_folder(self: &Rc<Self>) {
        let UpdateStep::Saved(path) = self.core.update_view().step else { return };
        if let Some(folder) = path.parent()
            && let Err(e) = crate::outside::open_file(folder)
        {
            self.toast_error(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_offers_the_runtime_of_the_refused_installer() {
        for (runtime, address) in [
            (Runtime::X64, "https://aka.ms/vc14/vc_redist.x64.exe"),
            (Runtime::Arm64, "https://aka.ms/vc14/vc_redist.arm64.exe"),
        ] {
            assert_eq!(runtime_offered(&runtime_action(runtime)).map(Runtime::address), Some(address));
        }
        for other in ["runtime:", "runtime:get", "runtime:https://example.invalid/", "copy:x64", "x64"] {
            assert_eq!(runtime_offered(other), None, "{other:?}");
        }
    }
}
