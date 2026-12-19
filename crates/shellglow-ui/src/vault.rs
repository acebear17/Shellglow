// SPDX-License-Identifier: GPL-3.0-only
//! The vault in the window (ADR 0020): choosing the master password, the recovery code shown once, the lock
//! screen's master password, PIN and recovery code, and a vault that belongs to another account. Hardening a
//! password takes seconds on purpose, so it never runs on the window's thread.

use crate::ui::{OTHER, Ui};
use shellglow_core::Error;
use shellglow_core::cli::Action;
use shellglow_core::engine::Core;
use shellglow_core::error::VaultError;
use shellglow_core::secret::Secret;
use shellglow_core::secrets::VaultStatus;
use shellglow_core::secrets::vaultfile::looks_like_recovery_code;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What happens once a new vault is made.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum After {
    Nothing,
    Lock,
}

/// What the lock screen asks for.
const CHECKING: i32 = 0;
const PASSWORD: i32 = 1;
const PIN: i32 = 2;
/// A forgotten master password: the recovery code, then a new master password twice (ADR 0020 D5b).
const CODE: i32 = 3;
const NEW: i32 = 4;
const AGAIN: i32 = 5;

/// What the lock screen's recovery has so far (ADR 0020 D5b): the code, the new master password, and when it
/// started. Left halfway, it goes after a while: whoever comes next starts again from the code.
pub struct Restoring {
    pub code: Option<Secret>,
    pub password: Option<Secret>,
    pub since: Instant,
}
pub const RESTORE_FOR: Duration = Duration::from_secs(120);

impl Restoring {
    fn new(code: Option<Secret>, password: Option<Secret>) -> Self {
        Self { code, password, since: Instant::now() }
    }
}

/// A recovery code that opens nothing (not one that isn't a code at all).
fn wrong_code(e: &Error) -> bool {
    matches!(e, Error::Vault(VaultError::WrongCode))
}

impl Ui {
    /// Run slow vault work on a thread of its own, then come back here with the result. Tests have no event
    /// loop to come back through, so there it runs in place.
    fn slow<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce(&Core) -> T + Send + 'static,
        then: impl FnOnce(&Rc<Ui>, T) + Send + 'static,
    ) {
        if cfg!(test) {
            let v = work(&self.core);
            then(self, v);
        } else {
            let core = self.core.clone();
            self.spawn(
                async move { tokio::task::spawn_blocking(move || work(&core)).await },
                move |ui, r| match r {
                    Ok(v) => then(ui, v),
                    // The work itself failed: a lock screen left busy would never take anything again.
                    Err(_) if ui.api().get_locked() => {
                        ui.lock_screen(ui.lock_mode(), false, &ui.say("vault-failed", "", ""));
                    }
                    Err(_) => ui.toast(&ui.say("vault-failed", "", ""), 2),
                },
            );
        }
    }

    /// The lock screen of every window.
    fn lock_screen(&self, mode: i32, busy: bool, problem: &str) {
        let status = self.core.vault_status();
        let rules = self.core.vault_rules();
        // The recovery code opens nothing for a vault from a newer Shellglow, nor where no vault is left.
        let recovery = rules.allow_recovery
            && match status {
                VaultStatus::Newer => false,
                VaultStatus::Missing => self.core.vault_set_aside(),
                _ => true,
            };
        let skip = self.may_skip();
        // Where nothing typed here can open the vault, or there is no tray to leave it in, Shellglow can still be
        // left.
        let quit = !busy
            && !skip
            && mode != CHECKING
            && (!self.has_tray()
                || !matches!(status, VaultStatus::Locked | VaultStatus::PinReady | VaultStatus::Open));
        // Stays, greyed, while it is being tried; not in the middle of the recovery code.
        let account = matches!(mode, PASSWORD | PIN) && self.core.account_unlock_ready();
        self.quit_armed.set(false);
        let note = match (mode, &status) {
            (NEW, _) => self.say("lock-new-note", &rules.min_password.to_string(), ""),
            (PASSWORD, VaultStatus::Newer) => self.say("lock-newer-note", "", ""),
            (PASSWORD, VaultStatus::Missing) => self.say("lock-gone-note", "", ""),
            _ => String::new(),
        };
        self.each_window(|a| {
            a.set_lock_mode(mode);
            a.set_lock_busy(busy);
            a.set_lock_problem(problem.into());
            a.set_lock_note(note.as_str().into());
            a.set_lock_recovery(recovery);
            a.set_lock_account(account);
            a.set_lock_skip(skip && !busy);
            a.set_lock_quit(quit);
            a.set_lock_focus(0);
        });
    }
    /// "Quit Shellglow" on a lock screen that can't be opened here.
    /// While sessions are running it is asked twice, so one click never ends them.
    pub fn lock_quit(&self) {
        let a = self.api();
        if !a.get_locked() || !a.get_lock_quit() || a.get_lock_busy() {
            return;
        }
        if self.closing_loses_nothing() || self.quit_armed.get() {
            let _ = slint::quit_event_loop();
            return;
        }
        self.quit_armed.set(true);
        let problem = self.quit_again_words();
        self.each_window(|a| a.set_lock_problem(problem.as_str().into()));
    }
    /// What the lock screen asks for now.
    pub fn lock_mode(&self) -> i32 {
        if self.core.secrets.has_pin() { PIN } else { PASSWORD }
    }
    /// The PIN's hours ran out while the lock screen asked for it: the master password now. A recovery left
    /// halfway starts again from the code.
    pub fn pin_ran_out(&self) {
        let a = self.api();
        if !a.get_locked() || a.get_lock_busy() {
            return;
        }
        if a.get_lock_mode() == PIN && !self.core.secrets.has_pin() {
            return self.lock_screen(PASSWORD, false, &self.say("pin-expired", "", ""));
        }
        let stale = self.restoring.borrow().as_ref().is_some_and(|r| r.since.elapsed() > RESTORE_FOR);
        if stale {
            self.restoring.borrow_mut().take();
            self.lock_screen(CODE, false, &self.say("code-again", "", ""));
        }
    }
    /// Why the vault can't be checked just now, in this system's terms.
    fn unchecked(&self) -> String {
        let word = if cfg!(windows) {
            "vault-unchecked-win"
        } else if cfg!(target_os = "macos") {
            "vault-unchecked-mac"
        } else {
            "vault-unchecked"
        };
        self.say(word, "", "")
    }

    /// At start, a vault that can't be checked just now may be left for later: nothing of it was opened in this
    /// run, so there is nothing of the person's behind the cover yet. Not when the organisation hides the whole
    /// application with the vault.
    fn may_skip(&self) -> bool {
        matches!(self.core.vault_status(), VaultStatus::Blocked(_))
            && !self.core.vault_opened_before()
            && !self.core.went_without_vault()
            && !self.core.settings.bool("vault.app_lock")
    }
    /// "Continue without saved passwords" on the lock screen.
    pub fn lock_skip(self: &Rc<Self>) {
        if self.may_skip() && !self.api().get_lock_busy() {
            self.core.go_without_vault();
            self.come_in();
        }
    }

    /// At the start: a vault that is there is checked (ADR 0020 D5) before anything is asked; what the command
    /// line asked for waits until the person is in.
    pub fn start_vault(self: &Rc<Self>, action: Action) {
        if self.core.vault_status() == VaultStatus::Missing {
            crate::start_action(self, &action);
            return;
        }
        self.waiting.borrow_mut().push(action);
        self.check_again();
    }

    /// Covered while the vault is checked; then asked for, or in.
    fn check_again(self: &Rc<Self>) {
        self.cover(true);
        self.lock_screen(CHECKING, true, "");
        self.slow(Core::check_vault, |ui, status| ui.checked(status));
    }

    fn checked(self: &Rc<Self>, status: VaultStatus) {
        match status {
            VaultStatus::Locked | VaultStatus::PinReady => self.lock_screen(self.lock_mode(), false, ""),
            VaultStatus::Open => self.opened(),
            VaultStatus::Missing if !self.core.vault_opened_before() => self.come_in(),
            // Nothing of this account's is in these: in, with the ways forward.
            VaultStatus::Missing
            | VaultStatus::OtherAccount
            | VaultStatus::Damaged
            | VaultStatus::Unbound
            | VaultStatus::Newer => self.turned_away(&status),
            // The person's own vault may be behind this (a login keyring still locked): the window stays covered,
            // and the master password tries the checks again.
            VaultStatus::Blocked(_) => self.lock_screen(PASSWORD, false, &self.unchecked()),
        }
    }

    /// A vault that can't be opened here. Before anything of it was open in this run: in, with the ways forward.
    /// After: someone may have changed its files to get past the lock, so the windows stay covered and only its
    /// recovery code (or the master password, should it come back) lets anyone in.
    fn turned_away(self: &Rc<Self>, status: &VaultStatus) {
        if !self.core.vault_opened_before()
            && *status != VaultStatus::Missing
            && !self.core.settings.bool("vault.app_lock")
        {
            self.come_in();
            return self.refused(status);
        }
        let word = match status {
            VaultStatus::OtherAccount => "vault-other",
            VaultStatus::Damaged => "vault-damaged",
            VaultStatus::Unbound => "vault-unbound-title",
            VaultStatus::Newer => "vault-newer",
            _ => "vault-gone",
        };
        let codes = self.core.vault_rules().allow_recovery;
        let mode = if codes && !matches!(status, VaultStatus::Newer | VaultStatus::Missing) {
            CODE
        } else {
            PASSWORD
        };
        self.restoring.borrow_mut().take();
        self.lock_screen(mode, false, &self.say(word, "", ""));
    }

    /// A vault that can't be opened here: a new one, or its recovery code. One from a newer Shellglow is only
    /// explained: it must never be replaced.
    fn refused(self: &Rc<Self>, status: &VaultStatus) {
        match status {
            VaultStatus::OtherAccount => {
                self.new_or_restore("vault-other", "vault-other-note", After::Nothing)
            }
            VaultStatus::Damaged => {
                self.new_or_restore("vault-damaged", "vault-damaged-note", After::Nothing)
            }
            VaultStatus::Unbound => {
                self.new_or_restore("vault-unbound-title", "vault-unbound", After::Nothing)
            }
            VaultStatus::Newer => self.prompt(
                &self.say("vault-newer", "", ""),
                &self.say("vault-newer-note", "", ""),
                None,
                &self.say("close", "", ""),
                false,
                Box::new(|_, _, _| {}),
            ),
            _ => {}
        }
    }

    /// Uncovered, and whatever was waiting for that goes ahead.
    fn come_in(self: &Rc<Self>) {
        self.restoring.borrow_mut().take();
        self.cover(false);
        self.lock_screen(self.lock_mode(), false, "");
        let waiting = std::mem::take(&mut *self.waiting.borrow_mut());
        for action in waiting {
            crate::start_action(self, &action);
        }
        self.show_question();
        // Messages shown while the window was covered are read now, not timed out unseen.
        self.time_toasts();
        // An update that finished downloading while the window was locked waits for this.
        self.refresh_update();
    }

    /// The vault was opened: in, and what can only be done with it open is done.
    fn opened(self: &Rc<Self>) {
        self.come_in();
        self.after_open();
    }

    /// What earlier versions kept in the keychain moves in (D10), then passwords nothing uses any more go: one
    /// after the other, as both change the vault's list of names. A vault not tied to the account says so (D4).
    fn after_open(self: &Rc<Self>) {
        if !self.core.vault_bound() {
            self.toast(&self.say("vault-not-bound", "", ""), 1);
        }
        self.slow(
            |c| c.keychain_has_secrets().then(|| c.move_keychain_secrets()),
            |ui, moved| {
                match moved {
                    Some(Ok(n)) if n > 0 => ui.toast(&ui.say("vault-moved", &n.to_string(), ""), 0),
                    Some(Err(e)) => ui.toast(&ui.vault_problem(&e), 2),
                    _ => {}
                }
                let core = ui.core.clone();
                ui.core.runtime.spawn(async move { core.sweep_secrets().await });
            },
        );
    }

    /// The master password, typed twice; `then` gets it. One too short, or typed differently the second time,
    /// is asked for again, saying why.
    fn ask_master(self: &Rc<Self>, problem: Option<String>, then: impl FnOnce(&Rc<Ui>, Secret) + 'static) {
        let min = self.core.vault_rules().min_password;
        let (title, next) = (self.say("vault-new", "", ""), self.say("vault-next", "", ""));
        let first_then: crate::ui::Then = Box::new(move |ui, yes, text| {
            let first = Secret::new(text);
            if !yes {
                return;
            }
            if first.expose().chars().count() < min {
                return ui.ask_master(Some(ui.say("vault-short", &min.to_string(), "")), then);
            }
            ui.prompt_secret(
                &ui.say("vault-again", "", ""),
                "",
                &ui.say("vault-make", "", ""),
                Box::new(move |ui, yes, text| {
                    let again = Secret::new(text);
                    if !yes {
                        return;
                    }
                    if again != first {
                        return ui.ask_master(Some(ui.say("vault-mismatch", "", "")), then);
                    }
                    then(ui, first);
                }),
            );
        });
        match problem {
            Some(p) => self.prompt_again(&title, &p, true, &next, first_then),
            None => self.prompt_secret(
                &title,
                &self.say("vault-new-note", &min.to_string(), ""),
                &next,
                first_then,
            ),
        }
    }

    /// Make the vault: the master password, then the recovery code shown once.
    pub fn setup_vault(self: &Rc<Self>, after: After) {
        self.make_vault(after, false);
    }

    /// The master password first; only once it is chosen is a vault that is there set aside (never deleted) and
    /// the new one made, in one go: giving up halfway, or a new one that can't be written, leaves everything as
    /// it was.
    fn make_vault(self: &Rc<Self>, after: After, aside: bool) {
        // Asking the account's keyring may take a moment: not on the window's thread.
        self.slow(Core::vault_can_be_made, move |ui, can| {
            if can {
                ui.choose_and_make(after, aside);
            } else {
                ui.toast(&ui.say("vault-no-binding", "", ""), 2);
            }
        });
    }
    fn choose_and_make(self: &Rc<Self>, after: After, aside: bool) {
        self.ask_master(None, move |ui, password| {
            // Locks from here on: a lock while it is made, or while its code is shown, is the one Lock asked for.
            let at = ui.locks.get();
            ui.toast(&ui.say("vault-making", "", ""), 0);
            ui.slow(
                move |c| if aside { c.replace_vault(&password) } else { c.create_vault(&password) },
                move |ui, made| match made {
                    Ok(code) => {
                        ui.after_open();
                        match code {
                            Some(code) => ui.show_code(&code, after, Some(at)),
                            None if ui.locks.get() != at => ui.made(After::Nothing),
                            None => ui.made(after),
                        }
                    }
                    Err(e) => ui.toast(&ui.vault_problem(&e), 2),
                },
            );
        });
    }

    /// The recovery code, once, in a dialog that only its own button closes. `made`: a vault was just made, and
    /// how many locks there had been then.
    fn show_code(self: &Rc<Self>, code: &Secret, after: After, made: Option<u32>) {
        self.prompt_code(
            &self.say("vault-code", "", ""),
            &self.say("vault-code-note", "", ""),
            code.expose(),
            &self.say("vault-code-done", "", ""),
            Box::new(move |ui, _, _| match made {
                // Locked (and back) while the code was shown: the lock that was to follow already happened.
                Some(at) if ui.locks.get() != at => ui.made(After::Nothing),
                Some(_) => ui.made(after),
                None => ui.then_after(after),
            }),
        );
    }

    /// A vault was just made: a PIN is offered (once a run), then what was to follow.
    fn made(self: &Rc<Self>, after: After) {
        if self.may_offer_pin() {
            self.offer_pin(None, after);
        } else {
            self.then_after(after);
        }
    }
    fn then_after(self: &Rc<Self>, after: After) {
        if after == After::Lock {
            self.lock_app();
        }
    }

    /// No vault, but one was set aside earlier ("Create a new vault" never deletes): its recovery code can still
    /// bring it back.
    fn ask_set_aside(self: &Rc<Self>, after: After) {
        self.new_or_restore("vault-aside", "vault-aside-note", after);
    }

    /// "Create a new vault" (the one there is set aside, never deleted) or, where policy allows, the recovery code.
    fn new_or_restore(self: &Rc<Self>, title: &str, note: &str, after: After) {
        let (title, note, fresh) =
            (self.say(title, "", ""), self.say(note, "", ""), self.say("vault-fresh", "", ""));
        let then: crate::ui::Then = Box::new(move |ui, yes, text| {
            if yes {
                ui.make_vault(after, true);
            } else if text == OTHER {
                ui.restore_vault(None, None);
            }
        });
        if self.core.vault_rules().allow_recovery {
            self.prompt_with_other(&title, &note, &fresh, &self.say("vault-restore", "", ""), then);
        } else {
            self.prompt(&title, &note, None, &fresh, false, then);
        }
    }

    /// The recovery code opens the vault here, tied to this account, with a new master password. The code is
    /// shown while typed, in letters that are told apart easily: it is long and read off paper.
    /// A code that opened nothing is asked for again, and the new master password chosen for it is kept.
    fn restore_vault(self: &Rc<Self>, problem: Option<String>, kept: Option<Secret>) {
        let (title, next) = (self.say("vault-restore", "", ""), self.say("vault-next", "", ""));
        let then: crate::ui::Then = Box::new(move |ui, yes, text| {
            let code = Secret::new(text);
            if !yes {
                return;
            }
            if !looks_like_recovery_code(&code) {
                return ui.restore_vault(Some(ui.say("not-a-code", "", "")), kept);
            }
            match kept {
                Some(password) => ui.restore_with(code, password),
                None => {
                    let check = code.clone();
                    ui.slow(
                        move |c| c.check_recovery_code(&check),
                        move |ui, r| match r {
                            Ok(()) => {
                                ui.ask_master(None, move |ui, password| ui.restore_with(code, password))
                            }
                            Err(e) if wrong_code(&e) => {
                                ui.restore_vault(Some(ui.say("wrong-code", "", "")), None)
                            }
                            Err(e) => ui.toast(&ui.vault_problem(&e), 2),
                        },
                    );
                }
            }
        });
        match problem {
            Some(p) => self.prompt_code_entry(&title, &p, true, &next, then),
            None => {
                self.prompt_code_entry(&title, &self.say("vault-restore-note", "", ""), false, &next, then)
            }
        }
    }
    fn restore_with(self: &Rc<Self>, code: Secret, password: Secret) {
        self.toast(&self.say("vault-making", "", ""), 0);
        let keep = password.clone();
        self.slow(
            move |c| c.restore_vault(&code, &password),
            move |ui, r| match r {
                Ok(()) => {
                    ui.toast(&ui.say("vault-restored", "", ""), 0);
                    ui.after_open();
                }
                Err(e) if wrong_code(&e) => {
                    ui.restore_vault(Some(ui.say("wrong-code-kept", "", "")), Some(keep))
                }
                Err(e) => ui.toast(&ui.vault_problem(&e), 2),
            },
        );
    }

    /// The Lock button: a vault first if there is none, then locked at once; nothing is asked while the windows
    /// are still uncovered (the PIN is offered once the person is back).
    pub fn lock_app(self: &Rc<Self>) {
        match self.core.vault_status() {
            VaultStatus::Missing if self.core.vault_rules().allow_recovery && self.core.vault_set_aside() => {
                self.ask_set_aside(After::Lock);
            }
            VaultStatus::Missing => self.setup_vault(After::Lock),
            VaultStatus::Open | VaultStatus::Locked | VaultStatus::PinReady => {
                self.core.lock();
                self.cover(true);
            }
            status @ (VaultStatus::OtherAccount
            | VaultStatus::Damaged
            | VaultStatus::Unbound
            | VaultStatus::Newer) => {
                self.refused(&status);
            }
            // Left for later at start: Lock checks it again, and the master password may open it now.
            VaultStatus::Blocked(_) => self.check_again(),
        }
    }
    /// Whether locking would ask something first, so the window has to be there.
    pub fn lock_asks(&self) -> bool {
        self.core.vault_status() != VaultStatus::Open
    }
    fn may_offer_pin(&self) -> bool {
        !self.pin_offered.get() && !self.core.secrets.has_pin() && self.core.vault_rules().allow_pin
    }

    /// A PIN for coming back after the app locks: offered once a run, when a vault is first made, when the
    /// person is back from a lock with the master password, and from Settings › Vault. It is typed twice; one
    /// that can't be used, or typed differently the second time, is asked again, saying why. It is chosen while
    /// the vault is open: nothing locks or uncovers here. Whatever the answer, \`after\` follows.
    fn offer_pin(self: &Rc<Self>, problem: Option<String>, after: After) {
        // Covered meanwhile: nothing is asked behind the cover, and it isn't counted as offered, so it is offered
        // once the person is back. What was to follow is done: the windows are already locked.
        if self.is_locked() {
            self.pin_offered.set(false);
            self.pin_pending.set(false);
            self.pin_owed.set(true);
            return;
        }
        self.pin_offered.set(true);
        self.pin_pending.set(true);
        let min = self.core.vault_rules().pin_min;
        let (title, yes) = (self.say("pin-offer", "", ""), self.say("pin-use", "", ""));
        let then: crate::ui::Then = Box::new(move |ui, yes, text| {
            ui.pin_pending.set(false);
            let pin = Secret::new(text);
            if !yes || pin.expose().is_empty() {
                return ui.then_after(after);
            }
            if pin.expose().chars().count() < min {
                return ui.offer_pin(Some(ui.say("pin-short", &min.to_string(), "")), after);
            }
            ui.pin_pending.set(true);
            ui.prompt_secret(
                &ui.say("pin-again", "", ""),
                "",
                &ui.say("pin-use", "", ""),
                Box::new(move |ui, yes, text| {
                    ui.pin_pending.set(false);
                    let again = Secret::new(text);
                    if !yes {
                        return ui.then_after(after);
                    }
                    if again != pin {
                        return ui.offer_pin(Some(ui.say("pin-mismatch", "", "")), after);
                    }
                    // Still pending while it is set: a lock now means no PIN was set, so it is offered again.
                    ui.pin_pending.set(true);
                    ui.slow(
                        move |c| c.set_pin(&pin),
                        move |ui, r| {
                            ui.pin_pending.set(false);
                            match r {
                                Ok(()) => {
                                    let waits = ui.core.secrets.pin_waits();
                                    ui.toast(&ui.say(if waits { "pin-waits" } else { "pin-on" }, "", ""), 0);
                                    ui.refresh_settings();
                                    ui.then_after(after);
                                }
                                // Locked meanwhile: nothing more is asked behind the cover.
                                Err(e) if ui.core.vault_status() == VaultStatus::Open => {
                                    ui.offer_pin(Some(ui.vault_problem(&e)), after)
                                }
                                Err(_) => {}
                            }
                        },
                    );
                }),
            );
        });
        match problem {
            Some(p) => self.prompt_again(&title, &p, true, &yes, then),
            None => self.prompt_secret(&title, &self.say("pin-note", &min.to_string(), ""), &yes, then),
        }
    }

    /// The lock screen's button: the PIN, the master password, or a step of the recovery code, checked off this
    /// thread.
    pub fn unlock(self: &Rc<Self>, text: &str) {
        let a = self.api();
        let mode = a.get_lock_mode();
        if a.get_lock_busy() || mode == CHECKING {
            return;
        }
        let typed = Secret::new(text);
        if typed.expose().is_empty() {
            return;
        }
        if matches!(mode, CODE | NEW | AGAIN) {
            return self.recovery_step(mode, typed);
        }
        let pin = mode == PIN;
        // Back from a lock with the master password: a PIN offer the lock interrupted is made again then. The PIN
        // is otherwise offered only when the vault is made, and from Settings › Vault (ADR 0027).
        let back = !pin && self.core.vault_opened_before();
        self.lock_screen(mode, true, "");
        self.slow(
            move |c| if pin { c.unlock_pin(&typed) } else { c.unlock(&typed) },
            move |ui, r| match r {
                Ok(()) => {
                    ui.opened();
                    if back && ui.pin_owed.replace(false) && ui.may_offer_pin() {
                        ui.offer_pin(None, After::Nothing);
                    }
                }
                Err(e) => ui.not_opened(&e),
            },
        );
    }

    /// "Unlock with your account" on the lock screen: at the start of a run only, where the person turned it on.
    /// When the account can't, the master password is asked for as before.
    pub fn unlock_with_account(self: &Rc<Self>) {
        let a = self.api();
        if !a.get_locked() || a.get_lock_busy() || !a.get_lock_account() {
            return;
        }
        self.lock_screen(a.get_lock_mode(), true, "");
        self.slow(Core::unlock_with_account, |ui, r| match r {
            Ok(()) => ui.opened(),
            Err(e) => ui.not_opened(&e),
        });
    }

    /// Why the lock screen didn't open, in the person's words; or, when the vault turned out not to be this
    /// account's after all, the ways forward.
    fn not_opened(self: &Rc<Self>, e: &Error) {
        let status = self.core.vault_status();
        if matches!(
            status,
            VaultStatus::OtherAccount | VaultStatus::Damaged | VaultStatus::Unbound | VaultStatus::Newer
        ) || (status == VaultStatus::Missing && self.core.vault_opened_before())
        {
            return self.turned_away(&status);
        }
        if status == VaultStatus::Missing {
            return self.come_in();
        }
        let problem = match status {
            VaultStatus::Blocked(_) => self.unchecked(),
            _ => self.vault_problem(e),
        };
        self.lock_screen(self.lock_mode(), false, &problem);
    }

    /// A vault error in the person's language; any other error as `explain` words it.
    pub fn vault_problem(&self, e: &Error) -> String {
        match e {
            Error::Vault(v) => self.vault_words(v),
            _ => self.explain(e),
        }
    }

    /// Every refusal the vault gives has its own words.
    pub fn vault_words(&self, refusal: &VaultError) -> String {
        use VaultError as V;
        let word = match refusal {
            V::TooManyTries { seconds } => return self.say("wait-seconds", &seconds.to_string(), ""),
            V::PasswordTooShort { least } => return self.say("vault-short", &least.to_string(), ""),
            V::PinTooShort { least } => return self.say("pin-short", &least.to_string(), ""),
            V::WrongPassword => "wrong-password",
            V::WrongPin => "wrong-pin",
            V::PinGone => "pin-gone",
            V::WrongCode => "wrong-code",
            V::NotACode => "not-a-code",
            V::PasswordNeeded => "pin-expired",
            V::NoRecoveryCode => "vault-no-code",
            V::CodesNotAllowed => "vault-no-codes-allowed",
            V::PinNotAllowed => "pin-not-allowed",
            V::NothingToRestore => "vault-gone",
            V::ChangedElsewhere => "vault-other-copy",
            V::AccountNotCarried => "vault-account-not-carried",
            V::AccountNotAllowed => "account-not-allowed",
            V::AccountOff => "account-is-off",
            V::AccountNotSet => "account-not-set",
            V::AccountFailed => "account-failed",
            V::Newer => "vault-newer",
            V::NoBinding => "vault-no-binding",
            V::NotTheSame => "vault-not-same",
            V::PinIsMaster | V::MasterIsPin => "pin-is-master",
            V::OtherAccount | V::FolderOfOtherAccount => "vault-other",
            V::SecretTooLong | V::HoldsTooMuch | V::TooLarge | V::TooManyPasswords => "vault-full",
            V::KeyringLocked(_) if cfg!(target_os = "macos") => "keychain-locked",
            V::KeyringLocked(_) => "keyring-locked",
        };
        self.say(word, "", "")
    }

    /// "Use the master password" on the lock screen, and "Back" from the recovery code.
    pub fn use_password(&self) {
        if !self.api().get_lock_busy() {
            self.restoring.borrow_mut().take();
            self.lock_screen(PASSWORD, false, "");
        }
    }

    /// "Use the recovery code" on the lock screen: for a forgotten master password.
    pub fn use_recovery(&self) {
        if !self.api().get_lock_busy() && self.core.vault_rules().allow_recovery {
            self.restoring.borrow_mut().take();
            self.lock_screen(CODE, false, "");
        }
    }

    /// The recovery code, then a new master password twice; then the vault opens tied to this account.
    fn recovery_step(self: &Rc<Self>, mode: i32, typed: Secret) {
        let min = self.core.vault_rules().min_password;
        match mode {
            // Mistyped: said at once, not after a new master password was chosen twice.
            CODE if !looks_like_recovery_code(&typed) => {
                self.lock_screen(CODE, false, &self.say("not-a-code", "", ""));
            }
            CODE => {
                // The code was mistyped after a new master password was chosen: straight on with that one.
                let kept = self.restoring.borrow_mut().take().and_then(|r| r.password);
                match kept {
                    Some(password) => self.restore_on_lock(typed, password),
                    // Checked now, so a wrong code is said before a new master password is chosen twice.
                    None => {
                        self.lock_screen(CODE, true, "");
                        let check = typed.clone();
                        self.slow(
                            move |c| c.check_recovery_code(&check),
                            move |ui, r| match r {
                                Ok(()) => {
                                    *ui.restoring.borrow_mut() = Some(Restoring::new(Some(typed), None));
                                    ui.lock_screen(NEW, false, "");
                                }
                                Err(e) if wrong_code(&e) => {
                                    ui.lock_screen(CODE, false, &ui.say("wrong-code", "", ""))
                                }
                                Err(e) => ui.lock_screen(CODE, false, &ui.vault_problem(&e)),
                            },
                        );
                    }
                }
            }
            NEW if typed.expose().chars().count() < min => {
                self.lock_screen(NEW, false, &self.say("vault-short", &min.to_string(), ""));
            }
            NEW => {
                if let Some(r) = self.restoring.borrow_mut().as_mut() {
                    r.password = Some(typed);
                }
                self.lock_screen(AGAIN, false, "");
            }
            _ => {
                let Some(Restoring { code: Some(code), password: Some(password), .. }) =
                    self.restoring.borrow_mut().take()
                else {
                    return self.lock_screen(CODE, false, "");
                };
                if typed != password {
                    *self.restoring.borrow_mut() = Some(Restoring::new(Some(code), None));
                    return self.lock_screen(NEW, false, &self.say("vault-mismatch", "", ""));
                }
                self.restore_on_lock(code, password);
            }
        }
    }

    /// The vault opens with the code and the new master password; a code that opens nothing is asked for again,
    /// keeping the new master password.
    fn restore_on_lock(self: &Rc<Self>, code: Secret, password: Secret) {
        self.lock_screen(AGAIN, true, "");
        let keep = password.clone();
        self.slow(
            move |c| c.restore_vault(&code, &password),
            move |ui, r| match r {
                Ok(()) => {
                    ui.opened();
                    ui.toast(&ui.say("vault-restored", "", ""), 0);
                }
                Err(e) if wrong_code(&e) => {
                    *ui.restoring.borrow_mut() = Some(Restoring::new(None, Some(keep)));
                    ui.lock_screen(CODE, false, &ui.say("wrong-code-kept", "", ""));
                }
                Err(e) => ui.lock_screen(CODE, false, &ui.vault_problem(&e)),
            },
        );
    }

    // ---- Settings › Vault ----

    /// The vault's own rows at the top of Settings › Vault: while it is open, the master password, a new recovery
    /// code and the PIN; otherwise, the way to make one, or what can be done with one that can't be used.
    pub fn vault_rows(&self) -> Vec<crate::SettingRow> {
        let row = |key: &str, title: &str, note: &str, action: &str| crate::SettingRow {
            key: key.into(),
            title: title.into(),
            note: note.into(),
            kind: 5,
            action: self.say(action, "", "").into(),
            ..crate::SettingRow::default()
        };
        let word = |id: &str| self.say(id, "", "");
        let status = self.core.vault_status();
        match status {
            VaultStatus::Open => {
                let mut rows = vec![row(
                    "vault:password",
                    &word("vault-password-row"),
                    &word("vault-password-row-note"),
                    "change",
                )];
                if self.core.vault_rules().allow_recovery {
                    rows.push(row(
                        "vault:code",
                        &word("vault-code-row"),
                        &word("vault-code-row-note"),
                        "vault-code-new",
                    ));
                }
                if self.core.secrets.has_pin() {
                    let note = if self.core.secrets.pin_waits() { "pin-waits" } else { "pin-row-note" };
                    rows.push(row("vault:pin-change", &word("pin-row"), &word(note), "change"));
                    rows.push(row("vault:pin", &word("pin-off-row"), &word("pin-off-row-note"), "turn-off"));
                } else if self.core.vault_rules().allow_pin {
                    rows.push(row("vault:pin-on", &word("pin-row"), &word("pin-row-off-note"), "turn-on"));
                }
                // Only where the system ties the vault to the account: there is nothing to open it with otherwise.
                if self.core.vault_bound() {
                    let title = word("account-row");
                    rows.push(if !self.core.vault_rules().allow_os_unlock {
                        crate::SettingRow {
                            locked: true,
                            from: word("managed").into(),
                            ..row("vault:account-managed", &title, &word("account-row-note"), "turn-on")
                        }
                    } else if self.core.account_unlock_on() {
                        row("vault:account-off", &title, &word("account-row-on-note"), "turn-off")
                    } else {
                        row("vault:account-on", &title, &word("account-row-note"), "turn-on")
                    });
                }
                rows
            }
            VaultStatus::Missing => {
                vec![row("vault:make", &word("vault-none-row"), &word("vault-none-row-note"), "set-up")]
            }
            VaultStatus::OtherAccount | VaultStatus::Damaged | VaultStatus::Unbound => {
                let title = match status {
                    VaultStatus::OtherAccount => "vault-other",
                    VaultStatus::Damaged => "vault-damaged",
                    _ => "vault-unbound-title",
                };
                vec![row("vault:refused", &word(title), &word("vault-refused-row-note"), "vault-ways")]
            }
            VaultStatus::Blocked(_) => {
                vec![row("vault:check", &word("vault-unchecked-row"), &self.unchecked(), "try-again")]
            }
            VaultStatus::Newer => vec![crate::SettingRow {
                key: "vault:newer".into(),
                title: word("vault-newer").into(),
                note: word("vault-newer-note").into(),
                kind: 5,
                ..crate::SettingRow::default()
            }],
            VaultStatus::Locked | VaultStatus::PinReady => Vec::new(),
        }
    }

    /// A vault row's button.
    pub fn vault_action(self: &Rc<Self>, what: &str) {
        let status = self.core.vault_status();
        match (what, &status) {
            ("make", VaultStatus::Missing) => {
                if self.core.vault_rules().allow_recovery && self.core.vault_set_aside() {
                    self.ask_set_aside(After::Nothing);
                } else {
                    self.setup_vault(After::Nothing);
                }
            }
            ("refused", VaultStatus::OtherAccount | VaultStatus::Damaged | VaultStatus::Unbound) => {
                self.refused(&status);
            }
            ("check", VaultStatus::Blocked(_)) => self.check_again(),
            ("password", VaultStatus::Open) => self.change_master(None, None),
            ("code", VaultStatus::Open) => self.new_code(None),
            // Only with the vault open (ADR 0027): it is written into the vault, off this thread.
            ("pin", VaultStatus::Open) => self.slow(
                |c| c.secrets.clear_pin(),
                |ui, r| {
                    match r {
                        Ok(()) => ui.toast(&ui.say("pin-off", "", ""), 0),
                        Err(e) => ui.toast(&ui.vault_problem(&e), 2),
                    }
                    ui.refresh_settings();
                },
            ),
            ("pin-on" | "pin-change", VaultStatus::Open) => self.offer_pin(None, After::Nothing),
            ("account-on", VaultStatus::Open) => self.account_on(None),
            ("account-off", VaultStatus::Open) => self.slow(Core::turn_off_account_unlock, |ui, r| {
                match r {
                    Ok(()) => ui.toast(&ui.say("account-off", "", ""), 0),
                    Err(e) => ui.toast(&ui.vault_problem(&e), 2),
                }
                ui.refresh_settings();
            }),
            _ => {}
        }
    }

    /// Lets the account open the vault at the start: what that means, and the master password, first (ADR 0064).
    fn account_on(self: &Rc<Self>, problem: Option<String>) {
        let (title, yes) = (self.say("account-row", "", ""), self.say("turn-on", "", ""));
        let then: crate::ui::Then = Box::new(|ui, yes, text| {
            let password = Secret::new(text);
            if !yes || password.expose().is_empty() {
                return;
            }
            ui.slow(
                move |c| c.turn_on_account_unlock(&password),
                |ui, r| {
                    match r {
                        Ok(()) => ui.toast(&ui.say("account-on", "", ""), 0),
                        Err(e @ Error::Vault(VaultError::WrongPassword)) => {
                            return ui.account_on(Some(ui.vault_problem(&e)));
                        }
                        Err(e) => ui.toast(&ui.vault_problem(&e), 2),
                    }
                    ui.refresh_settings();
                },
            );
        });
        match problem {
            Some(p) => self.prompt_again(&title, &p, true, &yes, then),
            None => self.prompt_secret(&title, &self.say("account-ask-note", "", ""), &yes, then),
        }
    }

    /// A new master password: the one there is first, then the new one twice. A mistyped current one is asked
    /// for again, keeping the new one.
    fn change_master(self: &Rc<Self>, problem: Option<String>, new: Option<Secret>) {
        let (title, next) = (self.say("vault-password-title", "", ""), self.say("vault-next", "", ""));
        let then: crate::ui::Then = Box::new(move |ui, yes, text| {
            let old = Secret::new(text);
            if !yes || old.expose().is_empty() {
                return;
            }
            match new {
                Some(new) => ui.change_master_to(old, new),
                None => ui.ask_master(None, move |ui, new| ui.change_master_to(old, new)),
            }
        });
        match problem {
            Some(p) => self.prompt_again(&title, &p, true, &next, then),
            None => self.prompt_secret(&title, &self.say("vault-password-note", "", ""), &next, then),
        }
    }
    fn change_master_to(self: &Rc<Self>, old: Secret, new: Secret) {
        self.toast(&self.say("vault-making", "", ""), 0);
        let keep = new.clone();
        self.slow(
            move |c| c.change_vault_password(&old, &new),
            move |ui, r| match r {
                Ok(()) => ui.toast(&ui.say("vault-password-done", "", ""), 0),
                Err(e @ Error::Vault(VaultError::WrongPassword)) => {
                    ui.change_master(Some(ui.vault_problem(&e)), Some(keep))
                }
                Err(e) => ui.toast(&ui.vault_problem(&e), 2),
            },
        );
    }

    /// A new recovery code, shown once; the old one stops working. It opens the vault without the account, so
    /// the master password is asked first.
    fn new_code(self: &Rc<Self>, problem: Option<String>) {
        let (title, next) = (self.say("vault-code-title", "", ""), self.say("vault-next", "", ""));
        let then: crate::ui::Then = Box::new(|ui, yes, text| {
            let password = Secret::new(text);
            if !yes || password.expose().is_empty() {
                return;
            }
            ui.toast(&ui.say("vault-making", "", ""), 0);
            ui.slow(
                move |c| c.new_recovery_code(&password),
                |ui, r| match r {
                    Ok(code) => ui.show_code(&code, After::Nothing, None),
                    Err(e @ Error::Vault(VaultError::WrongPassword)) => {
                        ui.new_code(Some(ui.vault_problem(&e)))
                    }
                    Err(e) => ui.toast(&ui.vault_problem(&e), 2),
                },
            );
        });
        match problem {
            Some(p) => self.prompt_again(&title, &p, true, &next, then),
            None => self.prompt_secret(&title, &self.say("vault-code-ask-note", "", ""), &next, then),
        }
    }
}
