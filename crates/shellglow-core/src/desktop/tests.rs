// SPDX-License-Identifier: GPL-3.0-only
//! A desktop with a session that only records what it is told, and the engine against real servers on
//! this computer: IronRDP's accepting side (see `rdp::tests`) and a small VNC one.

use super::keys::{Key, Mods, Pressed, Stroke};
use super::rdp::tests::{self as rdp_server, Then};
use super::*;
use crate::access::SystemClock;
use crate::engine::{Client, Core, Parts, host_keys};
use crate::live::{Notice, State};
use crate::model::{Host, Options, Protocol};
use crate::secret::Secret;
use crate::secrets::{MemoryKeychain, NoRunner, VaultPlace};
use crate::session::{Answer, KnownHosts, Question, net::Tcp};
use crate::store::Store;
use crate::transfer::testing::TempDir;
use shellglow_policy::{Layer, Policy, RawValue, Source};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zeroize::Zeroizing;

// ---- the picture ----

#[test]
fn a_new_screen_is_black_and_says_all_of_it_changed() {
    let s = Screen::new(4, 2, 100).unwrap();
    assert_eq!(s.size(), (4, 2));
    assert!(s.lock().rgba.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
    let c = s.take();
    assert!(c.resized && c.damage.is_empty());
    assert!(s.take().is_empty());
    assert!(!s.changed());
}

#[test]
fn a_screen_larger_than_allowed_is_refused() {
    assert!(Screen::new(100, 100, 9_999).is_err());
    let s = Screen::new(10, 10, 100).unwrap();
    assert!(s.resize(11, 10).is_err());
    assert!(s.resize(5, 20).is_ok());
}

#[test]
fn damage_is_kept_inside_the_screen_and_not_twice() {
    let s = Screen::new(100, 100, 1 << 20).unwrap();
    s.take();
    s.damage(Rect { x: 10, y: 10, width: 20, height: 20 });
    // Inside what is already noted: nothing new.
    s.damage(Rect { x: 12, y: 12, width: 4, height: 4 });
    // Around it: replaces it.
    s.damage(Rect { x: 0, y: 0, width: 50, height: 50 });
    // Partly outside: cut. Wholly outside or empty: dropped.
    s.damage(Rect { x: 90, y: 90, width: 50, height: 50 });
    s.damage(Rect { x: 100, y: 0, width: 5, height: 5 });
    s.damage(Rect { x: 0, y: 0, width: 0, height: 5 });
    assert_eq!(
        s.take().damage,
        vec![Rect { x: 0, y: 0, width: 50, height: 50 }, Rect { x: 90, y: 90, width: 10, height: 10 }]
    );
}

#[test]
fn many_small_changes_become_one_so_the_list_stays_short() {
    let s = Screen::new(2000, 100, 1 << 20).unwrap();
    s.take();
    for i in 0..1000u16 {
        s.damage(Rect { x: i * 2, y: i % 50, width: 1, height: 1 });
    }
    let c = s.take();
    assert!(c.damage.len() <= 64, "{}", c.damage.len());
    let all = c.damage.iter().copied().reduce(Rect::around).unwrap();
    assert!(all.x == 0 && all.width >= 1999);
}

#[test]
fn a_new_size_replaces_what_was_noted() {
    let s = Screen::new(10, 10, 1000).unwrap();
    s.take();
    s.damage(Rect { x: 0, y: 0, width: 1, height: 1 });
    s.resize(20, 20).unwrap();
    s.damage(Rect { x: 0, y: 0, width: 1, height: 1 });
    let c = s.take();
    assert!(c.resized && c.damage.is_empty());
}

#[test]
fn wiping_leaves_nothing_of_the_picture() {
    let s = Screen::new(3, 3, 100).unwrap();
    s.lock().rgba.fill(77);
    s.wipe();
    assert_eq!(s.size(), (3, 3));
    assert!(s.lock().rgba.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
}

#[test]
fn resolutions_are_read_as_written_and_nonsense_is_refused() {
    assert_eq!(parse_resolution("window"), Some(None));
    assert_eq!(parse_resolution(""), Some(None));
    assert_eq!(parse_resolution("1920x1080"), Some(Some((1920, 1080))));
    assert_eq!(parse_resolution(" 2560 × 1440 "), Some(Some((2560, 1440))));
    assert_eq!(parse_resolution("3840*2160"), Some(Some((3840, 2160))));
    for bad in ["1920", "0x0", "100x100", "99999x10", "wide", "1920x", "-5x800"] {
        assert_eq!(parse_resolution(bad), None, "{bad}");
    }
    assert_eq!(fit_size(1001, 701), (1000, 700));
    assert_eq!(fit_size(0, 60_000), (200, MAX_SIDE));
}

#[test]
fn scaling_places_the_picture() {
    let screen = (1920, 1080);
    assert_eq!(Scaling::Original.place(screen, (800.0, 600.0)), (1920.0, 1080.0));
    assert_eq!(Scaling::Stretch.place(screen, (800.0, 600.0)), (800.0, 600.0));
    assert_eq!(Scaling::Zoom(50).place(screen, (800.0, 600.0)), (960.0, 540.0));
    // Fit keeps the shape.
    let (w, h) = Scaling::Fit.place(screen, (960.0, 1000.0));
    assert!((w - 960.0).abs() < 0.01 && (h - 540.0).abs() < 0.01);
    // A pane with no size yet doesn't make a picture with none.
    let (w, h) = Scaling::Fit.place(screen, (0.0, 0.0));
    assert!(w >= 1.0 && h >= 1.0);
    assert_eq!(Scaling::from_setting("fit"), Scaling::Fit);
    assert_eq!(Scaling::from_setting("original"), Scaling::Original);
    assert_eq!(Scaling::from_setting("150%"), Scaling::Zoom(150));
    assert_eq!(Scaling::from_setting("9000"), Scaling::Zoom(Scaling::MAX_ZOOM));
    assert_eq!(Scaling::from_setting("nonsense"), Scaling::Fit);
    for s in [Scaling::Fit, Scaling::Original, Scaling::Stretch, Scaling::Zoom(75)] {
        assert_eq!(Scaling::from_setting(&s.id()), s);
    }
}

#[test]
fn the_clipboard_never_goes_further_than_allowed() {
    use Clipboard::{Both, FromRemote, Off, ToRemote};
    assert_eq!(Clipboard::default(), Off);
    assert_eq!(Clipboard::from_setting("anything else"), Off);
    for c in [Off, ToRemote, FromRemote, Both] {
        assert_eq!(Clipboard::from_setting(c.id()), c);
        assert_eq!(c.within(Off), Off);
        assert_eq!(c.within(Both), c);
        assert_eq!(Off.within(c), Off);
    }
    assert_eq!(Both.within(ToRemote), ToRemote);
    assert_eq!(Both.within(FromRemote), FromRemote);
    assert_eq!(ToRemote.within(FromRemote), Off);
}

// ---- a desktop and its session ----

/// A session that only notes what it is told.
#[derive(Default)]
struct Noted {
    inputs: Mutex<Vec<Input>>,
    view_only: Mutex<Vec<bool>>,
    clipboard: Mutex<Vec<Clipboard>>,
    closed: Mutex<u32>,
    /// How many of the next inputs it refuses, as one that is far behind does.
    refuses: Mutex<usize>,
}

impl Noted {
    fn inputs(&self) -> Vec<Input> {
        std::mem::take(&mut *self.inputs.lock().unwrap())
    }
    /// Do something of which the first inputs are refused, this many at most.
    fn refusing<T>(&self, inputs: usize, act: impl FnOnce() -> T) -> T {
        *self.refuses.lock().unwrap() = inputs;
        let done = act();
        *self.refuses.lock().unwrap() = 0;
        done
    }
}

impl Remote for Noted {
    fn send(&self, input: Input) -> crate::Result<()> {
        let mut refuses = self.refuses.lock().unwrap();
        if *refuses > 0 {
            *refuses -= 1;
            return Err(crate::Error::Connect("far behind".into()));
        }
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }
    fn security(&self) -> Security {
        Security {
            kind: Kind::Vnc,
            exposure: Exposure::Plain,
            protection: String::new(),
            nla: None,
            fingerprint: None,
            pinned: false,
        }
    }
    fn name(&self) -> String {
        "desk".into()
    }
    fn resizes(&self) -> bool {
        true
    }
    fn view_only(&self, on: bool) {
        self.view_only.lock().unwrap().push(on);
    }
    fn clipboard(&self, mode: Clipboard) {
        self.clipboard.lock().unwrap().push(mode);
    }
    fn close(&self) {
        *self.closed.lock().unwrap() += 1;
    }
}

type Told = Arc<Mutex<Vec<Notice>>>;

fn desktop(plan: Plan) -> (Arc<Desktop>, Arc<Noted>, Told) {
    let told: Told = Arc::default();
    let t = told.clone();
    let d = Desktop::new(
        "d1",
        "h1",
        "desk",
        plan,
        (1000, 700, 100),
        Arc::new(move |_, n| t.lock().unwrap().push(n)),
    )
    .unwrap();
    let remote = Arc::new(Noted::default());
    d.attach(remote.clone());
    (d, remote, told)
}

const NONE: Mods = Mods { ctrl: false, alt: false, shift: false, meta: false };

#[test]
fn nothing_is_sent_before_a_session_runs_or_after_it_ended() {
    let d = Desktop::new("d", "h", "t", Plan::new(Kind::Rdp), (800, 600, 100), Arc::new(|_, _| {})).unwrap();
    assert_eq!(d.state(), State::Connecting(String::new()));
    assert!(d.security().is_none() && d.connected_for().is_none());
    d.pointer(1, 1, 1);
    d.key(Pressed::Char('a'), true, NONE);
    let remote = Arc::new(Noted::default());
    d.attach(remote.clone());
    assert_eq!(d.state(), State::Ready);
    assert!(d.connected_for().is_some());
    assert!(remote.inputs().is_empty(), "what was done while connecting is not replayed");
    d.pointer(1, 1, 1);
    assert_eq!(remote.inputs(), vec![Input::Pointer { x: 1, y: 1, buttons: 1 }]);
    d.set_state(State::Retrying(3));
    assert!(d.connected_for().is_none());
    d.pointer(2, 2, 0);
    assert!(remote.inputs().is_empty());
}

#[test]
fn the_pointer_stays_on_the_remote_screen() {
    let (d, remote, _) = desktop(Plan::new(Kind::Vnc));
    d.pointer(60_000, 60_000, 0);
    assert_eq!(remote.inputs(), vec![Input::Pointer { x: 999, y: 699, buttons: 0 }]);
    d.wheel(5, 5, 0, 0);
    assert!(remote.inputs().is_empty());
    d.wheel(5, 5, -1, 0);
    assert_eq!(remote.inputs(), vec![Input::Wheel { x: 5, y: 5, vertical: -1, horizontal: 0 }]);
}

#[test]
fn only_looking_sends_nothing_at_all() {
    let mut plan = Plan::new(Kind::Vnc);
    plan.view_only = true;
    plan.clipboard = Clipboard::Both;
    plan.clipboard_most = Clipboard::Both;
    let (d, remote, _) = desktop(plan);
    assert!(d.is_view_only());
    assert_eq!(*remote.view_only.lock().unwrap(), vec![true]);
    d.key(Pressed::Char('a'), true, NONE);
    d.combo(Combo::CtrlAltDel);
    d.pointer(3, 3, 1);
    d.wheel(3, 3, 1, 0);
    d.resize(640, 480, 100);
    assert!(d.copy_to_remote(Zeroizing::new("secret".into())).is_err());
    assert!(remote.inputs().is_empty());

    d.set_view_only(false);
    assert_eq!(remote.view_only.lock().unwrap().last(), Some(&false));
    d.pointer(3, 3, 1);
    assert_eq!(remote.inputs().len(), 1);
}

#[test]
fn turning_only_looking_on_lets_go_of_held_keys_first() {
    let (d, remote, _) = desktop(Plan::new(Kind::Rdp));
    d.key(Pressed::Key(Key::Control), true, Mods { ctrl: true, ..NONE });
    assert!(d.holds_keys());
    remote.inputs();
    d.set_view_only(true);
    assert!(!d.holds_keys());
    assert_eq!(remote.inputs(), vec![Input::Strokes(vec![Stroke::Key(Key::Control, false)])]);
}

#[test]
fn over_rdp_a_character_is_sent_without_shift_after_every_reconnect_too() {
    let shift = Mods { shift: true, ..NONE };
    let plus = || Input::Strokes(vec![Stroke::Text('+')]);
    let goes = |down| Input::Strokes(vec![Stroke::Key(Key::Shift, down)]);
    let at = |buttons| Input::Pointer { x: 3, y: 3, buttons };
    // VNC sends a character with Shift held, as every viewer does.
    let vnc = vec![goes(true), plus(), at(0), goes(false)];
    for (kind, expected) in [(Kind::Rdp, vec![plus(), at(0)]), (Kind::Vnc, vnc)] {
        let (d, mut remote, _) = desktop(Plan::new(kind));
        for connection in 1..=3 {
            d.key(Pressed::Key(Key::Shift), true, shift);
            d.key(Pressed::Char('+'), true, shift);
            // A mere move: no button is down, whatever was when the connection before ended.
            d.pointer(3, 3, 0);
            d.key(Pressed::Key(Key::Shift), false, NONE);
            assert_eq!(remote.inputs(), expected, "{kind:?}, connection {connection}");
            // What a reconnect does: the session is gone, in the middle of a drag here, the host is read again, the
            // next session runs.
            d.pointer(3, 3, 1);
            d.detach();
            d.apply_plan(Plan::new(kind));
            remote = Arc::new(Noted::default());
            d.attach(remote.clone());
        }
    }
}

#[test]
fn the_pointer_finds_shift_pressed_when_it_is_held() {
    let shift = Mods { shift: true, ..NONE };
    let goes = |down| Input::Strokes(vec![Stroke::Key(Key::Shift, down)]);
    let at = |buttons| Input::Pointer { x: 3, y: 3, buttons };
    for kind in [Kind::Rdp, Kind::Vnc] {
        let (d, remote, _) = desktop(Plan::new(kind));
        d.key(Pressed::Key(Key::Shift), true, shift);
        [0, 1, 1, 0].into_iter().for_each(|buttons| d.pointer(3, 3, buttons));
        d.key(Pressed::Key(Key::Shift), false, NONE);
        assert_eq!(remote.inputs(), [goes(true), at(0), at(1), at(1), at(0), goes(false)], "{kind:?}");

        // Pressed while a button is down, and that let go at once: what is dragged is dropped with Shift.
        d.pointer(3, 3, 1);
        d.key(Pressed::Key(Key::Shift), true, shift);
        d.pointer(3, 3, 0);
        d.key(Pressed::Key(Key::Shift), false, NONE);
        assert_eq!(remote.inputs(), [at(1), goes(true), at(0), goes(false)], "{kind:?}");
    }
}

#[test]
fn over_rdp_shift_that_types_comes_back_for_a_click_or_the_wheel_only() {
    let shift = Mods { shift: true, ..NONE };
    let goes = |down| Input::Strokes(vec![Stroke::Key(Key::Shift, down)]);
    let typed = |c| Input::Strokes(vec![Stroke::Text(c)]);
    let at = |buttons| Input::Pointer { x: 3, y: 3, buttons };
    let (d, remote, _) = desktop(Plan::new(Kind::Rdp));
    d.key(Pressed::Key(Key::Shift), true, shift);
    // The mouse gets a knock while somebody types: Shift isn't pressed and let go there around each character.
    for c in ['A', 'B'] {
        d.key(Pressed::Char(c), true, shift);
        d.pointer(3, 3, 0);
    }
    assert_eq!(remote.inputs(), [typed('A'), at(0), typed('B'), at(0)]);
    d.pointer(3, 3, 1);
    d.pointer(3, 3, 0);
    assert_eq!(remote.inputs(), [goes(true), at(1), at(0)]);
    d.key(Pressed::Char('C'), true, shift);
    d.wheel(3, 3, 1, 0);
    let let_go = |c| Input::Strokes(vec![Stroke::Key(Key::Shift, false), Stroke::Text(c)]);
    let turned = Input::Wheel { x: 3, y: 3, vertical: 1, horizontal: 0 };
    assert_eq!(remote.inputs(), [let_go('C'), goes(true), turned]);
    d.key(Pressed::Key(Key::Shift), false, NONE);
    assert_eq!(remote.inputs(), [goes(false)]);

    // Typed in the middle of a drag: what is dragged is still dropped with Shift. The move after it is only a move.
    d.key(Pressed::Key(Key::Shift), true, shift);
    d.pointer(3, 3, 1);
    d.key(Pressed::Char('D'), true, shift);
    d.pointer(3, 3, 0);
    assert_eq!(remote.inputs(), [goes(true), at(1), let_go('D'), goes(true), at(0)]);
    d.key(Pressed::Char('E'), true, shift);
    d.pointer(3, 3, 0);
    d.key(Pressed::Key(Key::Shift), false, NONE);
    assert_eq!(remote.inputs(), [let_go('E'), at(0)]);
}

/// A session that is far behind refuses what is done, and that is lost. What it would have said of Shift isn't.
#[test]
fn over_rdp_what_was_refused_of_shift_is_said_before_the_next_thing() {
    let shift = Mods { shift: true, ..NONE };
    let goes = |down| Input::Strokes(vec![Stroke::Key(Key::Shift, down)]);
    let at = |buttons| Input::Pointer { x: 3, y: 3, buttons };
    let (d, remote, _) = desktop(Plan::new(Kind::Rdp));
    d.key(Pressed::Key(Key::Shift), true, shift);
    d.key(Pressed::Char('A'), true, shift);
    assert_eq!(remote.inputs(), [Input::Strokes(vec![Stroke::Text('A')])]);

    // A click with a Shift that has typed is lost. The next one still finds it pressed, once.
    remote.refusing(usize::MAX, || [1, 0].into_iter().for_each(|buttons| d.pointer(3, 3, buttons)));
    [1, 0].into_iter().for_each(|buttons| d.pointer(3, 3, buttons));
    assert_eq!(remote.inputs(), [goes(true), at(1), at(0)]);
    // Only Shift is refused: a click without it would be something else than what was done.
    d.key(Pressed::Char('B'), true, shift);
    remote.inputs();
    remote.refusing(1, || d.pointer(3, 3, 1));
    assert!(remote.inputs().is_empty());
    d.pointer(3, 3, 0);
    assert_eq!(remote.inputs(), [goes(true), at(0)]);

    // A character is lost, and with it that Shift comes up for it. It doesn't stay down there.
    remote.refusing(usize::MAX, || d.key(Pressed::Char('C'), true, shift));
    d.key(Pressed::Key(Key::Shift), false, NONE);
    d.key(Pressed::Char('d'), true, NONE);
    assert_eq!(remote.inputs(), [goes(false), Input::Strokes(vec![Stroke::Text('d')])]);

    // Both Shift keys right after a character are lost. The one still held is found pressed by the next key.
    let (right, left) = (Pressed::Key(Key::ShiftRight), Pressed::Key(Key::Left));
    d.key(Pressed::Key(Key::Shift), true, shift);
    d.key(Pressed::Char('A'), true, shift);
    d.key(right, true, shift);
    remote.inputs();
    remote.refusing(usize::MAX, || d.key(right, false, shift));
    d.key(left, true, shift);
    let found = Input::Strokes(vec![
        Stroke::Key(Key::Shift, true),
        Stroke::Key(Key::ShiftRight, false),
        Stroke::Key(Key::Left, true),
    ]);
    assert_eq!(remote.inputs(), [found]);
    d.key(left, false, shift);
    d.key(Pressed::Key(Key::Shift), false, NONE);
    remote.inputs();

    // A drop is lost. The button comes up there with the next move, and finds the Shift that is held by then.
    d.pointer(3, 3, 1);
    remote.refusing(1, || d.pointer(3, 3, 0));
    d.key(Pressed::Key(Key::Shift), true, shift);
    d.key(Pressed::Char('E'), true, shift);
    remote.inputs();
    [0, 0].into_iter().for_each(|buttons| d.pointer(3, 3, buttons));
    assert_eq!(remote.inputs(), [goes(true), at(0), at(0)]);
}

/// One thing a person does at a desktop. A key or the button goes down, or comes up when it is down.
#[derive(Clone, Copy, Debug)]
enum Does {
    Key(Key),
    /// Both Shift keys come up, and only this one, the last, is reported, as on Windows.
    BothUp(Key),
    /// What is held is reported going down again, as some systems do while it is.
    Repeats,
    Types,
    Button,
    Moves,
    Turns,
    /// The keyboard goes elsewhere, whatever is held.
    Leaves,
}

/// What is held at this computer and at the remote one, as the remote one was told.
#[derive(Default)]
struct Held {
    done: Vec<Does>,
    /// How many inputs of each were refused, in the walk where that happens.
    refused: Vec<usize>,
    here: Vec<Key>,
    there: Vec<Key>,
    /// The Shift keys that have typed, and that the remote computer doesn't know of since.
    typed: Vec<Key>,
    /// The modifiers pressed since the last character.
    since: Vec<Key>,
    /// Modifiers that were held together until one came up, and weren't there yet. With one of them pressed since the
    /// last character, that can mean something there.
    together: Vec<Vec<Key>>,
    button: u8,
    button_there: u8,
}

const SHIFTS: [Key; 2] = [Key::Shift, Key::ShiftRight];

fn is_shift(k: &Key) -> bool {
    SHIFTS.contains(k)
}
/// The same keys, whatever their order.
fn same(a: &[Key], b: &[Key]) -> bool {
    a.len() == b.len() && a.iter().all(|k| b.contains(k))
}
fn modifiers(keys: &[Key]) -> Vec<Key> {
    keys.iter().copied().filter(|k| k.is_modifier()).collect()
}

impl Held {
    /// All a person can do now, with these keys.
    fn things(&self, keys: &[Key]) -> Vec<Does> {
        let mut things: Vec<_> = keys.iter().copied().map(Does::Key).collect();
        things.extend([Does::Types, Does::Button, Does::Moves, Does::Turns, Does::Leaves]);
        things.extend((!self.here.is_empty()).then_some(Does::Repeats));
        if SHIFTS.iter().all(|k| self.here.contains(k)) {
            things.extend(SHIFTS.map(Does::BothUp));
        }
        things
    }

    fn mods(&self) -> Mods {
        Mods {
            ctrl: self.here.contains(&Key::Control),
            alt: self.here.contains(&Key::AltGr),
            shift: self.here.iter().any(is_shift),
            meta: false,
        }
    }

    /// Do one thing.
    fn act(&mut self, does: Does, d: &Desktop) {
        self.done.push(does);
        match does {
            Does::Key(k) => {
                let down = !self.here.contains(&k);
                self.here.retain(|h| *h != k);
                self.here.extend(down.then_some(k));
                d.key(Pressed::Key(k), down, self.mods());
            }
            Does::BothUp(last) => {
                self.here.retain(|h| !is_shift(h));
                d.key(Pressed::Key(last), false, self.mods());
            }
            Does::Repeats => self.here.iter().for_each(|k| d.key(Pressed::Key(*k), true, self.mods())),
            Does::Types => {
                [true, false].into_iter().for_each(|down| d.key(Pressed::Char('x'), down, self.mods()))
            }
            Does::Button => {
                self.button ^= 1;
                d.pointer(3, 3, self.button);
            }
            Does::Moves => d.pointer(3, 3, self.button),
            Does::Turns => d.wheel(3, 3, 1, 0),
            Does::Leaves => {
                self.here.clear();
                d.release_keys();
            }
        }
        assert_eq!(d.holds_keys(), !self.here.is_empty(), "{:?}", self.done);
    }

    /// Do one thing, and compare what arrives with what is held here.
    fn after(&mut self, does: Does, d: &Desktop, remote: &Noted) {
        let mut before = self.here.clone();
        self.act(does, d);
        let done = &self.done;
        let ups = match does {
            Does::Key(k) if before.contains(&k) => vec![k],
            Does::BothUp(Key::Shift) => vec![Key::ShiftRight, Key::Shift],
            Does::BothUp(_) => SHIFTS.to_vec(),
            _ => Vec::new(),
        };
        let shift_since = before.iter().any(|k| is_shift(k) && self.since.contains(k));
        let mods = self.mods();
        let text = matches!(does, Does::Types) && mods.ctrl == mods.alt;
        // Whether the remote computer has to know by now exactly what is held here.
        let tells = match does {
            // A Shift is told of when it comes up without having typed.
            Does::Key(k) if is_shift(&k) => ups.contains(&k) && !self.typed.contains(&k),
            Does::BothUp(_) => ups.iter().any(|k| !self.typed.contains(k)),
            // Another modifier takes along what happened with Shift since the last character.
            Does::Key(k) if k.is_modifier() => ups.is_empty() || shift_since,
            Does::Key(_) => ups.is_empty(),
            Does::Repeats => self.here.iter().any(|k| !k.is_modifier()),
            Does::Types => !text,
            Does::Moves => self.button != 0,
            Does::Button | Does::Turns => true,
            Does::Leaves => false,
        };
        // A mere move of the pointer may find it pressed, unless it has typed.
        let may_tell = tells || matches!(does, Does::Moves) && !before.iter().any(|k| self.typed.contains(k));
        let silent = match does {
            Does::Key(Key::Shift | Key::ShiftRight) | Does::BothUp(_) | Does::Repeats => !tells,
            Does::Leaves => before.is_empty(),
            _ => false,
        };
        for up in ups {
            let held = modifiers(&before);
            if up.is_modifier() && held.len() > 1 && held.iter().any(|k| self.since.contains(k)) {
                self.together.push(held);
            }
            before.retain(|k| *k != up);
            self.since.retain(|k| *k != up);
            self.typed.retain(|k| *k != up);
        }
        match does {
            Does::Key(k) if self.here.contains(&k) && k.is_modifier() => {
                self.typed.retain(|t| *t != k);
                self.since.push(k);
            }
            Does::Leaves => {
                self.typed.clear();
                self.since.clear();
                self.together.clear();
            }
            _ => {}
        }

        let arrived = remote.inputs();
        assert_eq!(arrived.is_empty(), silent, "{done:?}: {arrived:?}");
        let mut told = false;
        self.together.retain(|keys| !same(keys, &modifiers(&self.there)));
        for (at, input) in arrived.iter().enumerate() {
            let Input::Strokes(strokes) = input else {
                assert_eq!(at + 1, arrived.len(), "{done:?}: something is pressed after the pointer");
                assert!(!tells || same(&self.there, &self.here), "{done:?}: it finds {:?}", self.there);
                continue;
            };
            for stroke in strokes {
                match *stroke {
                    Stroke::Key(k, true) => {
                        let again = self.there.contains(&k);
                        assert!(!again || !k.is_modifier(), "{done:?}: {k:?} is pressed twice");
                        self.there.extend((!again).then_some(k));
                        told |= is_shift(&k);
                        let whole = !tells || is_shift(&k) || same(&self.there, &self.here);
                        assert!(whole, "{done:?}: {k:?} is pressed with {:?}", self.there);
                    }
                    Stroke::Key(k, false) => {
                        let known = self.there.contains(&k) || matches!(does, Does::Leaves);
                        assert!(known, "{done:?}: {k:?} comes up without having gone down");
                        self.there.retain(|t| *t != k);
                    }
                    Stroke::Text(_) => {
                        assert!(modifiers(&self.there).is_empty(), "{done:?}: {:?}", self.there);
                    }
                    Stroke::Place(..) => {
                        assert!(same(&self.there, &self.here), "{done:?}: it finds {:?}", self.there);
                    }
                }
                self.together.retain(|keys| !same(keys, &modifiers(&self.there)));
            }
        }
        assert!(may_tell || !told, "{done:?}: nothing needs Shift, and it is pressed: {arrived:?}");
        if text {
            // It was typing, whatever was pressed for it.
            self.typed = self.here.iter().copied().filter(is_shift).collect();
            self.since.clear();
            self.together.clear();
        }
        if tells || told {
            assert!(same(&self.there, &self.here), "{done:?}: {:?} is held there: {arrived:?}", self.there);
            assert!(self.together.is_empty(), "{done:?}: {:?} never were together there", self.together);
            self.typed.clear();
        }
        assert!(self.there.iter().all(|k| self.here.contains(k)), "{done:?}: still {:?}", self.there);
        let still = self.here.iter().any(|k| k.is_modifier());
        assert!(still || self.together.is_empty(), "{done:?}: {:?} never were together there", self.together);
    }

    /// Do one thing of which the first inputs are refused, this many at most, and compare Shift there with Shift
    /// here. Only Shift is told again.
    fn after_refusing(&mut self, (refused, does): (usize, Does), d: &Desktop, remote: &Noted) {
        self.refused.push(refused);
        remote.refusing(refused, || self.act(does, d));
        let done = (&self.done, &self.refused);
        let shifts = |keys: &[Key]| SHIFTS.map(|k| keys.contains(&k));
        for input in remote.inputs() {
            let strokes = match input {
                Input::Strokes(strokes) => strokes,
                other => {
                    // The wheel needs Shift, and so does a button that goes down, is down or comes up there.
                    let mut needs_shift = true;
                    if let Input::Pointer { buttons, .. } = other {
                        needs_shift = self.button_there != 0 || buttons != 0;
                        self.button_there = buttons;
                    }
                    let same = shifts(&self.there) == shifts(&self.here);
                    assert!(same || !needs_shift, "{done:?}: {:?}", self.there);
                    continue;
                }
            };
            for stroke in strokes {
                match stroke {
                    Stroke::Key(k, down) if is_shift(&k) => {
                        self.there.retain(|t| *t != k);
                        self.there.extend(down.then_some(k));
                    }
                    Stroke::Text(_) => {
                        assert!(self.there.is_empty(), "{done:?}: typed with {:?}", self.there)
                    }
                    Stroke::Place(_, true) => {
                        assert_eq!(shifts(&self.there), shifts(&self.here), "{done:?}");
                    }
                    _ => {}
                }
            }
        }
        let stays = self.there.iter().any(|k| !self.here.contains(k));
        assert!(refused > 0 || !stays, "{done:?}: {:?} stays down", self.there);
    }

    /// All that what comes next can depend on.
    fn state(&self, d: &Desktop) -> String {
        let sorted = |keys: &[Key]| {
            let mut names: Vec<String> = keys.iter().map(|k| format!("{k:?}")).collect();
            names.sort();
            names
        };
        let sets = [&self.there, &self.typed, &self.since].map(|keys| sorted(keys));
        let mut together: Vec<_> = self.together.iter().map(|keys| sorted(keys)).collect();
        together.sort();
        together.dedup();
        let buttons = (self.button, self.button_there);
        format!("{:?} {sets:?} {together:?} {buttons:?} {:?}", self.here, d.typist)
    }
}

/// Does each thing once in every state that can be reached, however long the way there is. Says how many there are.
fn everywhere<T: Copy>(
    things: impl Fn(&Held) -> Vec<T>,
    after: impl Fn(&mut Held, T, &Desktop, &Noted),
) -> usize {
    let (d, remote, _) = desktop(Plan::new(Kind::Rdp));
    let go = |way: &[T]| {
        // A session that has just begun, as after a reconnect.
        d.attach(remote.clone());
        remote.inputs();
        let mut held = Held::default();
        way.iter().for_each(|thing| after(&mut held, *thing, &d, &remote));
        held
    };
    let mut known = HashSet::new();
    let mut ways = VecDeque::from([Vec::new()]);
    while let Some(way) = ways.pop_front() {
        for thing in things(&go(&way)) {
            let further = [&way[..], &[thing]].concat();
            if known.insert(go(&further).state(&d)) {
                ways.push_back(further);
            }
        }
    }
    known.len()
}

#[test]
fn over_rdp_only_text_arrives_without_shift_in_whatever_order_things_are_done() {
    let keys = [Key::Shift, Key::ShiftRight, Key::Control, Key::AltGr, Key::Left];
    let states = everywhere(|held| held.things(&keys), Held::after);
    assert!(states > 1000, "only {states} states");
}

#[test]
fn over_rdp_shift_is_right_again_whatever_was_refused() {
    // More inputs than any one thing sends.
    const ALL: usize = 9;
    // Each is taken, refused, or, where the pointer needs Shift first, refused in part.
    let things = |held: &Held| {
        let things = held.things(&[Key::Shift, Key::ShiftRight, Key::Control]).into_iter();
        let ways = things.flat_map(|does| {
            let in_part = matches!(does, Does::Button | Does::Moves | Does::Turns).then_some(1);
            [0, ALL].into_iter().chain(in_part).map(move |refused| (refused, does))
        });
        ways.collect()
    };
    let states = everywhere(things, Held::after_refusing);
    assert!(states > 1000, "only {states} states");
}

#[test]
fn locking_lets_go_of_keys_and_forgets_what_was_copied() {
    let mut plan = Plan::new(Kind::Rdp);
    plan.clipboard = Clipboard::Both;
    plan.clipboard_most = Clipboard::Both;
    let (d, remote, told) = desktop(plan);
    d.key(Pressed::Key(Key::Shift), true, Mods { shift: true, ..NONE });
    assert_eq!(d.heard(RemoteEvent::Clipboard("from there".into())), Next::Stay);
    assert!(told.lock().unwrap().iter().any(|n| matches!(n, Notice::Clipboard)));
    remote.inputs();
    d.locked();
    assert!(!d.holds_keys());
    assert_eq!(remote.inputs(), vec![Input::Strokes(vec![Stroke::Key(Key::Shift, false)])]);
    assert!(d.take_copied().is_none());
}

#[test]
fn the_clipboard_is_off_unless_chosen_and_each_way_is_its_own() {
    // The default plan: nothing goes either way, and it can't be turned on.
    let (d, remote, told) = desktop(Plan::new(Kind::Rdp));
    assert_eq!(d.clipboard(), Clipboard::Off);
    assert!(d.copy_to_remote(Zeroizing::new("x".into())).is_err());
    d.heard(RemoteEvent::Clipboard("from there".into()));
    assert!(d.take_copied().is_none());
    assert!(!told.lock().unwrap().iter().any(|n| matches!(n, Notice::Clipboard)));
    assert_eq!(d.set_clipboard(Clipboard::Both), Clipboard::Off);
    assert!(remote.inputs().is_empty());

    // Allowed to here only: asking for both gives that much.
    let mut plan = Plan::new(Kind::Rdp);
    plan.clipboard_most = Clipboard::FromRemote;
    let (d, remote, _) = desktop(plan);
    assert_eq!(d.set_clipboard(Clipboard::Both), Clipboard::FromRemote);
    assert_eq!(remote.clipboard.lock().unwrap().last(), Some(&Clipboard::FromRemote));
    assert!(d.copy_to_remote(Zeroizing::new("x".into())).is_err());
    d.heard(RemoteEvent::Clipboard("from there".into()));
    assert_eq!(d.take_copied().as_deref().map(String::as_str), Some("from there"));
    assert!(d.take_copied().is_none(), "taken once");
    // Turned off again: what waited is forgotten.
    d.heard(RemoteEvent::Clipboard("again".into()));
    assert_eq!(d.set_clipboard(Clipboard::Off), Clipboard::Off);
    assert!(d.take_copied().is_none());
    assert!(remote.inputs().is_empty());
}

#[test]
fn too_much_clipboard_text_is_refused_both_ways() {
    let mut plan = Plan::new(Kind::Vnc);
    plan.clipboard = Clipboard::Both;
    plan.clipboard_most = Clipboard::Both;
    let (d, remote, _) = desktop(plan);
    let much = "x".repeat(MAX_CLIPBOARD + 1);
    assert!(d.copy_to_remote(Zeroizing::new(much.clone())).is_err());
    d.heard(RemoteEvent::Clipboard(much));
    assert!(d.take_copied().is_none());
    assert!(remote.inputs().is_empty());
    d.copy_to_remote(Zeroizing::new("fine".into())).unwrap();
    assert_eq!(remote.inputs(), vec![Input::Clipboard(Zeroizing::new("fine".into()))]);
}

#[test]
fn the_window_is_told_once_until_it_took_the_changes() {
    let (d, _, told) = desktop(Plan::new(Kind::Vnc));
    let outputs = |told: &Told| told.lock().unwrap().iter().filter(|n| matches!(n, Notice::Output)).count();
    for _ in 0..50 {
        assert_eq!(d.heard(RemoteEvent::Changed), Next::Stay);
    }
    assert_eq!(outputs(&told), 1);
    d.take_changes();
    d.heard(RemoteEvent::Changed);
    assert_eq!(outputs(&told), 2);
}

#[test]
fn the_remote_screen_follows_the_pane_unless_its_size_is_fixed() {
    let (d, remote, _) = desktop(Plan::new(Kind::Rdp));
    assert!(d.follows_pane());
    d.resize(1280, 720, 125);
    d.resize(1280, 720, 125);
    assert_eq!(remote.inputs(), vec![Input::Resize { width: 1280, height: 720, scale: 125 }]);
    assert_eq!(d.wanted(), (1280, 720, 125));

    let mut plan = Plan::new(Kind::Rdp);
    plan.resolution = Some((1920, 1080));
    let (d, remote, _) = desktop(plan);
    assert!(!d.follows_pane());
    assert_eq!(d.screen().size(), (1920, 1080));
    d.resize(640, 480, 100);
    assert!(remote.inputs().is_empty());
    assert_eq!(d.wanted(), (1920, 1080, 100));
}

#[test]
fn what_a_session_says_decides_what_happens_next() {
    let (d, _, _) = desktop(Plan::new(Kind::Rdp));
    assert_eq!(d.heard(RemoteEvent::Remake { width: 800, height: 600 }), Next::Remake);
    assert_eq!(d.heard(RemoteEvent::Closed(None)), Next::Over(None));
    assert_eq!(d.heard(RemoteEvent::Closed(Some("gone".into()))), Next::Over(Some("gone".into())));
    assert_eq!(d.heard(RemoteEvent::Ended("signed out".into())), Next::Ended("signed out".into()));
}

#[tokio::test]
async fn closing_says_goodbye_once_and_forgets_everything() {
    let mut plan = Plan::new(Kind::Rdp);
    plan.clipboard = Clipboard::Both;
    plan.clipboard_most = Clipboard::Both;
    let (d, remote, _) = desktop(plan);
    d.screen().lock().rgba.fill(200);
    d.heard(RemoteEvent::Clipboard("kept".into()));
    *d.typed.lock().unwrap() = Some(("ada".into(), Secret::new("pw")));
    d.close();
    d.close();
    assert!(d.is_closed());
    d.until_closed().await;
    assert_eq!(*remote.closed.lock().unwrap(), 1);
    assert!(d.take_copied().is_none());
    assert!(d.typed.lock().unwrap().is_none());
    assert!(d.screen().lock().rgba.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
    d.pointer(1, 1, 1);
    assert!(remote.inputs().is_empty());
    // A session that arrives after the pane was closed is ended at once.
    let late = Arc::new(Noted::default());
    d.attach(late.clone());
    assert_eq!(*late.closed.lock().unwrap(), 1);
    assert!(d.security().is_none());
}

// ---- the engine ----

struct Managed(Vec<(&'static str, RawValue)>);
impl Source for Managed {
    fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
        match layer {
            Layer::MachineManaged => self.0.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect(),
            _ => BTreeMap::new(),
        }
    }
}

struct World {
    core: Arc<Core>,
    _dir: TempDir,
}

fn world(policy: Vec<(&'static str, RawValue)>) -> World {
    let dir = TempDir::new();
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: if policy.is_empty() { Policy::default() } else { Policy::load(&Managed(policy)) },
        keychain: Arc::new(MemoryKeychain::new()),
        vault: VaultPlace::pretend(dir.0.join("vault")),
        runner: Arc::new(NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: dir.0.join("profile"),
        tell: Arc::new(|_| {}),
        runtime: tokio::runtime::Handle::current(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
        claims: None,
    })
    .unwrap();
    core.create_vault(&Secret::new("correct horse battery")).unwrap();
    World { core, _dir: dir }
}

const PANE: (u16, u16, u32) = (800, 600, 100);

impl World {
    /// A saved RDP host for the server on this port, with this password kept for it (none: nothing saved).
    async fn rdp_host(&self, port: u16, password: Option<&str>) -> String {
        let password = match password {
            Some(p) => Some(self.core.keep_secret("ada", Secret::new(p)).await.unwrap()),
            None => None,
        };
        self.host(Protocol::Rdp, port, Some(rdp_server::NAME), password)
    }
    fn host(
        &self,
        protocol: Protocol,
        port: u16,
        user: Option<&str>,
        password: Option<crate::secret::SecretRef>,
    ) -> String {
        self.core
            .save_host(Host {
                label: "desk".into(),
                address: "localhost".into(),
                protocol,
                options: Options {
                    port: Some(port),
                    username: user.map(Into::into),
                    password,
                    ..Options::default()
                },
                ..Host::default()
            })
            .unwrap()
    }
    fn set_extra(&self, host: &str, key: &str, value: &str) {
        let mut h = self.core.host(host).unwrap();
        h.extra.insert(key.into(), value.into());
        self.core.save_host(h).unwrap();
    }
    /// The question a desktop waits on.
    async fn question(&self, d: &Desktop) -> crate::engine::Pending {
        let find = || self.core.questions().into_iter().find(|q| q.session == d.id);
        until("a question", || find().is_some()).await;
        find().unwrap()
    }
    /// Answers the question about the certificate the way a person does on first use.
    async fn trust(&self, d: &Desktop) {
        let q = self.question(d).await;
        assert!(matches!(q.question, Question::HostKey { .. }), "{:?}", q.question);
        self.core.answer(q.id, Answer::Trust);
    }
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..600 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never happened: {what}");
}

async fn ready(d: &Desktop) {
    until("the desktop is ready", || {
        assert!(!matches!(d.state(), State::Ended(_)), "{:?}", d.state());
        d.state() == State::Ready
    })
    .await;
}

async fn ended(d: &Desktop) -> String {
    until("the desktop ended", || matches!(d.state(), State::Ended(_))).await;
    match d.state() {
        State::Ended(why) => why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_rdp_certificate_is_asked_about_once_and_remembered() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(Vec::new());
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let d = w.core.open_desktop(&host, PANE).unwrap();
    assert_eq!(w.core.desktops().len(), 1);

    let q = w.question(&d).await;
    let Question::HostKey { host: shown, algorithm, fingerprint, previous } = &q.question else {
        panic!("{:?}", q.question)
    };
    assert_eq!(shown, &format!("localhost:{port}"));
    assert_eq!(algorithm, "RDP certificate, SHA-256");
    assert_eq!(fingerprint, &rdp_server::fingerprint());
    assert_eq!(previous, &None);
    w.core.answer(q.id, Answer::Trust);
    ready(&d).await;
    until("successful desktop in history", || w.core.visit_host(&host) == Some(host.clone())).await;
    let security = d.security().unwrap();
    assert!(security.pinned && security.nla == Some(true));
    assert_eq!(w.core.store.known_key("localhost", port, "rdp-tls"), Some(rdp_server::fingerprint()));
    // The picture is the size of the pane it was opened for.
    assert_eq!(d.wanted(), (800, 600, 100));

    w.core.close_desktop(&d.id);
    assert!(w.core.desktops().is_empty() && d.is_closed());

    // The same certificate again: nobody is asked.
    let d = w.core.open_desktop(&host, PANE).unwrap();
    ready(&d).await;
    assert!(w.core.questions().is_empty());
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_a_certificate_once_does_not_remember_it() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(Vec::new());
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let d = w.core.open_desktop(&host, PANE).unwrap();
    let q = w.question(&d).await;
    w.core.answer(q.id, Answer::Once);
    ready(&d).await;
    assert_eq!(w.core.store.known_key("localhost", port, "rdp-tls"), None);
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_rdp_certificate_is_said_to_have_changed_and_refusing_it_ends_the_attempt() {
    let (port, mut seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(Vec::new());
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let old = "ab".repeat(32);
    w.core.store.remember("localhost", port, "rdp-tls", &old).unwrap();

    let d = w.core.open_desktop(&host, PANE).unwrap();
    let q = w.question(&d).await;
    let Question::HostKey { previous, fingerprint, .. } = &q.question else { panic!("{:?}", q.question) };
    assert_eq!(previous.as_deref(), Some(old.as_str()));
    assert_eq!(fingerprint, &rdp_server::fingerprint());
    w.core.answer(q.id, Answer::Cancel);
    ended(&d).await;
    // Nothing was signed in to, and what was known before is still what is known.
    assert_eq!(seen.recv().await, Some(rdp_server::Seen::Gone));
    assert_eq!(w.core.store.known_key("localhost", port, "rdp-tls"), Some(old));
    // Refused: not tried again by itself.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(matches!(d.state(), State::Ended(_)));
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_can_accept_only_certificates_the_system_trusts() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(vec![("desktop.require_certificate_verification", RawValue::Bool(true))]);
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    // Even one a person accepted before.
    w.core.store.remember("localhost", port, "rdp-tls", &rdp_server::fingerprint()).unwrap();
    let d = w.core.open_desktop(&host, PANE).unwrap();
    let why = ended(&d).await;
    assert!(why.contains("trusted"), "{why}");
    assert!(w.core.questions().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_can_require_nla() {
    let (port, _seen) = rdp_server::server(false, Then::Stay).await;
    let w = world(vec![("desktop.rdp_require_nla", RawValue::Bool(true))]);
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let d = w.core.open_desktop(&host, PANE).unwrap();
    assert!(d.plan().require_nla);
    ended(&d).await;
    assert!(w.core.questions().is_empty(), "refused before any certificate or sign-in");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_password_is_asked_for_again_and_never_sent_twice() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(Vec::new());
    let host = w.rdp_host(port, Some("an old password")).await;
    w.core.store.remember("localhost", port, "rdp-tls", &rdp_server::fingerprint()).unwrap();
    let before = w.core.host(&host).unwrap().options.password;
    assert!(before.is_some());
    let d = w.core.open_desktop(&host, PANE).unwrap();

    let q = w.question(&d).await;
    let Question::SignIn { user, retry, port: asked_port, .. } = &q.question else {
        panic!("{:?}", q.question)
    };
    assert_eq!((user.as_str(), *retry, *asked_port), (rdp_server::NAME, false, port));
    w.core.answer(q.id, Answer::Text(vec![Secret::new(rdp_server::NAME), Secret::new("also wrong")]));
    until("asked again", || {
        w.core.questions().iter().any(|q| matches!(q.question, Question::SignIn { retry: true, .. }))
    })
    .await;
    let q = w.question(&d).await;
    w.core.answer(q.id, Answer::Text(vec![Secret::new(rdp_server::NAME), Secret::new(rdp_server::PASSWORD)]));
    ready(&d).await;
    // What was typed was not saved: nobody asked for that.
    assert_eq!(w.core.host(&host).unwrap().options.password, before);
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn giving_up_on_the_sign_in_ends_the_attempt() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(Vec::new());
    let host = w.rdp_host(port, None).await;
    let d = w.core.open_desktop(&host, PANE).unwrap();
    let q = w.question(&d).await;
    assert!(matches!(q.question, Question::SignIn { .. }), "asked before anything is connected");
    w.core.answer(q.id, Answer::Cancel);
    ended(&d).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_can_keep_saved_passwords_away_from_desktops() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let w = world(vec![("desktop.allow_saved_passwords", RawValue::Bool(false))]);
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let d = w.core.open_desktop(&host, PANE).unwrap();
    // The saved one would have worked; it is asked for instead.
    let q = w.question(&d).await;
    assert!(matches!(q.question, Question::SignIn { .. }), "{:?}", q.question);
    // Asking to save it changes nothing either.
    w.core.answer(
        q.id,
        Answer::Text(vec![
            Secret::new(rdp_server::NAME),
            Secret::new(rdp_server::PASSWORD),
            Secret::new("save"),
        ]),
    );
    w.trust(&d).await;
    ready(&d).await;
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_rdp_session_is_tried_again_and_closing_stops_that() {
    let (port, mut seen) = rdp_server::server(true, Then::Vanish).await;
    let w = world(Vec::new());
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    w.core.store.remember("localhost", port, "rdp-tls", &rdp_server::fingerprint()).unwrap();
    let d = w.core.open_desktop(&host, PANE).unwrap();
    until("waiting to try again", || matches!(d.state(), State::Retrying(_))).await;
    // It comes back by itself: the server sees a second session begin.
    assert_eq!(seen.recv().await, Some(rdp_server::Seen::Running));
    let again = tokio::time::timeout(Duration::from_secs(20), seen.recv()).await.expect("connected again");
    assert_eq!(again, Some(rdp_server::Seen::Running));
    w.core.close_desktop(&d.id);
    let state = d.state();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(d.state(), state, "a closed desktop does nothing more");
    assert!(w.core.desktops().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_session_stays_ended_when_reconnecting_is_off() {
    let (port, _seen) = rdp_server::server(true, Then::Vanish).await;
    let w = world(vec![("desktop.auto_reconnect", RawValue::Bool(false))]);
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    w.core.store.remember("localhost", port, "rdp-tls", &rdp_server::fingerprint()).unwrap();
    let d = w.core.open_desktop(&host, PANE).unwrap();
    assert!(!ended(&d).await.is_empty());
    // By hand it connects again, in the same pane and with the same picture.
    let screen = d.screen().clone();
    w.core.reconnect_desktop(&d.id).unwrap();
    assert!(!matches!(d.state(), State::Ended(_)));
    assert!(Arc::ptr_eq(&screen, d.screen()));
    ended(&d).await;
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn several_desktops_run_together_and_one_ending_leaves_the_others() {
    let (port, _seen) = rdp_server::server(true, Then::Stay).await;
    let (gone_port, _gone) = rdp_server::server(true, Then::Vanish).await;
    let w = world(vec![("desktop.auto_reconnect", RawValue::Bool(false))]);
    for p in [port, gone_port] {
        w.core.store.remember("localhost", p, "rdp-tls", &rdp_server::fingerprint()).unwrap();
    }
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let failing = w.rdp_host(gone_port, Some(rdp_server::PASSWORD)).await;
    let all: Vec<_> = (0..4).map(|_| w.core.open_desktop(&host, PANE).unwrap()).collect();
    let lost = w.core.open_desktop(&failing, PANE).unwrap();
    for d in &all {
        ready(d).await;
    }
    ended(&lost).await;
    assert!(all.iter().all(|d| d.state() == State::Ready));
    // Each has its own picture.
    assert!(!Arc::ptr_eq(all[0].screen(), all[1].screen()));
    w.core.close_desktop(&all[0].id);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(all[1..].iter().all(|d| d.state() == State::Ready));
    assert_eq!(w.core.desktops().len(), 4);
    w.core.shut_down().await;
    assert!(all.iter().all(|d| d.is_closed()));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_listening_ends_the_attempt_with_a_reason() {
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let w = world(Vec::new());
    let host = w.rdp_host(port, Some(rdp_server::PASSWORD)).await;
    let d = w.core.open_desktop(&host, PANE).unwrap();
    assert!(!ended(&d).await.is_empty());
}

// ---- which program, and what is planned ----

#[tokio::test]
async fn policy_decides_which_program_opens_a_desktop() {
    let rdp = |w: &World| w.core.host(&w.host(Protocol::Rdp, 3389, None, None)).unwrap();
    let w = world(Vec::new());
    let mut h = rdp(&w);
    assert_eq!(w.core.desktop_client(&h).unwrap(), Client::Embedded);
    // A host may choose the system's program for itself.
    h.extra.insert(host_keys::CLIENT.into(), "system".into());
    assert_eq!(w.core.desktop_client(&h).unwrap(), Client::System);
    // Not a desktop at all.
    let ssh = Host { protocol: Protocol::Ssh, ..Host::default() };
    assert!(w.core.desktop_client(&ssh).is_err());

    let w = world(vec![("desktop.allow_embedded_rdp", RawValue::Bool(false))]);
    let h = rdp(&w);
    assert_eq!(w.core.desktop_client(&h).unwrap(), Client::System);
    assert!(w.core.open_desktop(&h.id, PANE).is_err());
    // VNC has its own switch.
    let vnc = w.core.host(&w.host(Protocol::Vnc, 5900, None, None)).unwrap();
    assert_eq!(w.core.desktop_client(&vnc).unwrap(), Client::Embedded);

    let w = world(vec![("desktop.allow_external_clients", RawValue::Bool(false))]);
    let mut h = rdp(&w);
    h.extra.insert(host_keys::CLIENT.into(), "system".into());
    assert_eq!(w.core.desktop_client(&h).unwrap(), Client::Embedded);

    let w = world(vec![
        ("desktop.allow_embedded_rdp", RawValue::Bool(false)),
        ("desktop.allow_external_clients", RawValue::Bool(false)),
    ]);
    assert!(matches!(w.core.desktop_client(&rdp(&w)), Err(crate::Error::Denied(_))));

    // What policy fixed, a host can't choose otherwise.
    let w = world(vec![("desktop.client", RawValue::Str("embedded".into()))]);
    let mut h = rdp(&w);
    h.extra.insert(host_keys::CLIENT.into(), "system".into());
    assert_eq!(w.core.desktop_client(&h).unwrap(), Client::Embedded);

    let w = world(vec![("sessions.disable_rdp", RawValue::Bool(true))]);
    assert!(w.core.desktop_client(&rdp(&w)).is_err());
}

#[tokio::test]
async fn the_plan_is_conservative_until_someone_chooses_otherwise() {
    let w = world(Vec::new());
    let id = w.host(Protocol::Rdp, 3389, None, None);
    let h = w.core.host(&id).unwrap();
    let plan = w.core.desktop_plan(&h, &h.options).unwrap();
    assert_eq!(plan.kind, Kind::Rdp);
    assert_eq!(plan.clipboard, Clipboard::Off);
    assert_eq!(plan.clipboard_most, Clipboard::Both);
    assert_eq!(plan.resolution, None);
    assert_eq!(plan.scaling, Scaling::Fit);
    assert!(!plan.view_only && plan.reconnect);
    assert_eq!(plan.timeout, Duration::from_secs(20));
    assert_eq!(plan.color_depth, 32);

    // A host's own choices.
    w.set_extra(&id, host_keys::CLIPBOARD, "both");
    w.set_extra(&id, host_keys::RESOLUTION, "1920x1080");
    w.set_extra(&id, host_keys::SCALING, "original");
    w.set_extra(&id, host_keys::RDP_COLOR_DEPTH, "16");
    w.set_extra(&id, host_keys::DOMAIN, "CORP");
    let mut h = w.core.host(&id).unwrap();
    h.options.read_only = Some(true);
    let plan = w.core.desktop_plan(&h, &h.options).unwrap();
    assert_eq!(plan.clipboard, Clipboard::Both);
    assert_eq!(plan.resolution, Some((1920, 1080)));
    assert_eq!(plan.scaling, Scaling::Original);
    assert_eq!(plan.color_depth, 16);
    assert_eq!(plan.domain.as_deref(), Some("CORP"));
    assert!(plan.view_only);
    // A resolution that makes no sense follows the pane instead.
    h.extra.insert(host_keys::RESOLUTION.into(), "huge".into());
    assert_eq!(w.core.desktop_plan(&h, &h.options).unwrap().resolution, None);
}

#[tokio::test]
async fn policy_limits_the_clipboard_whatever_a_host_chooses() {
    let both = |w: &World| {
        let id = w.host(Protocol::Vnc, 5900, None, None);
        w.set_extra(&id, host_keys::CLIPBOARD, "both");
        let h = w.core.host(&id).unwrap();
        w.core.desktop_plan(&h, &h.options).unwrap()
    };
    let w = world(vec![("desktop.allow_clipboard", RawValue::Bool(false))]);
    let plan = both(&w);
    assert_eq!((plan.clipboard, plan.clipboard_most), (Clipboard::Off, Clipboard::Off));

    let w = world(vec![("desktop.clipboard", RawValue::Str("to_remote".into()))]);
    let plan = both(&w);
    assert_eq!((plan.clipboard, plan.clipboard_most), (Clipboard::ToRemote, Clipboard::ToRemote));

    let w = world(vec![("desktop.clipboard", RawValue::Str("off".into()))]);
    let plan = both(&w);
    assert_eq!((plan.clipboard, plan.clipboard_most), (Clipboard::Off, Clipboard::Off));
}

// ---- VNC ----

/// A VNC server that asks for no password and encrypts nothing. It says hello and then reads until the
/// client leaves; `stay` false: it leaves first.
async fn vnc_server(stay: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                s.write_all(b"RFB 003.008\n").await.ok()?;
                s.read_exact(&mut buf[..12]).await.ok()?;
                // One way to sign in: none.
                s.write_all(&[1, 1]).await.ok()?;
                s.read_exact(&mut buf[..1]).await.ok()?;
                s.write_all(&0u32.to_be_bytes()).await.ok()?;
                s.read_exact(&mut buf[..1]).await.ok()?;
                let mut init = Vec::new();
                init.extend(320u16.to_be_bytes());
                init.extend(240u16.to_be_bytes());
                init.extend([0u8; 16]);
                init.extend(4u32.to_be_bytes());
                init.extend(b"desk");
                s.write_all(&init).await.ok()?;
                if !stay {
                    return None;
                }
                while s.read(&mut buf).await.ok()? > 0 {}
                Some(())
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unencrypted_vnc_session_is_never_called_private() {
    let port = vnc_server(true).await;
    let w = world(Vec::new());
    let host = w.host(Protocol::Vnc, port, None, None);
    let d = w.core.open_desktop(&host, PANE).unwrap();
    ready(&d).await;
    let security = d.security().unwrap();
    assert_eq!(security.kind, Kind::Vnc);
    assert_eq!(security.exposure, Exposure::Plain);
    assert!(!security.exposure.is_private());
    assert!(security.protection.is_empty() && security.fingerprint.is_none());
    assert_eq!(d.remote_name(), "desk");
    assert_eq!(d.screen().size(), (320, 240));
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn policy_can_refuse_vnc_without_encryption() {
    let port = vnc_server(true).await;
    let w = world(vec![("desktop.require_encryption", RawValue::Bool(true))]);
    let host = w.host(Protocol::Vnc, port, None, None);
    let d = w.core.open_desktop(&host, PANE).unwrap();
    let why = ended(&d).await;
    assert!(why.to_lowercase().contains("encrypt"), "{why}");
    assert!(d.security().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_vnc_session_is_tried_again() {
    let port = vnc_server(false).await;
    let w = world(Vec::new());
    let host = w.host(Protocol::Vnc, port, None, None);
    let d = w.core.open_desktop(&host, PANE).unwrap();
    until("waiting to try again", || matches!(d.state(), State::Retrying(_))).await;
    w.core.close_desktop(&d.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnect_reads_the_saved_desktop_again() {
    let port = vnc_server(true).await;
    let w = world(Vec::new());
    let host = w.host(Protocol::Vnc, port, None, None);
    let d = w.core.open_desktop(&host, PANE).unwrap();
    ready(&d).await;
    w.core.disconnect_desktop(&d.id);
    w.set_extra(&host, "desktop.scaling", "stretch");
    w.set_extra(&host, "desktop.clipboard", "to_remote");
    w.core.reconnect_desktop(&d.id).unwrap();
    ready(&d).await;
    assert_eq!(d.plan().scaling, Scaling::Stretch);
    assert_eq!(d.clipboard(), Clipboard::ToRemote);
    until("history", || w.core.visit_host(&host) == Some(host.clone())).await;
    assert_eq!(w.core.visits().len(), 1);
    assert_eq!(w.core.visits()[0].desktop, Some(Protocol::Vnc));
    assert!(w.core.visits()[0].host.is_none());
    w.core.close_desktop(&d.id);
    w.core.store.remove::<Host>(std::slice::from_ref(&host), "").unwrap();
    assert!(w.core.visit_host(&host).is_none());
    w.core.clear_history().unwrap();
    assert!(w.core.visits().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn locking_the_app_reaches_every_desktop() {
    let port = vnc_server(true).await;
    let w = world(Vec::new());
    let host = w.host(Protocol::Vnc, port, None, None);
    let d = w.core.open_desktop(&host, PANE).unwrap();
    ready(&d).await;
    d.key(Pressed::Key(Key::Control), true, Mods { ctrl: true, ..NONE });
    assert!(d.holds_keys());
    w.core.desktops_locked();
    assert!(!d.holds_keys());
    w.core.close_desktop(&d.id);
}

// ---- what a connection finds out, noted on the host as it is saved then (#180) ----

#[tokio::test(flavor = "multi_thread")]
async fn a_vnc_server_found_encrypted_is_noted_without_undoing_edits_made_meanwhile() {
    let w = world(Vec::new());
    let id = w.host(Protocol::Vnc, 5901, None, None);
    let from = w.core.basis(&w.core.host(&id).unwrap());
    // Edited while connecting: renamed, coloured, another setting of its own.
    let mut h = w.core.host(&id).unwrap();
    h.label = "renamed meanwhile".into();
    h.color = "teal".into();
    h.extra.insert("vnc_quality".into(), "low".into());
    w.core.save_host(h).unwrap();
    let edited = w.core.host(&id).unwrap();
    w.core.note_vnc_encrypted(&id, &from).unwrap();
    let now = w.core.host(&id).unwrap();
    assert_eq!(now.extra.get("vnc_encrypted").map(String::as_str), Some("true"));
    let mut expected = edited;
    expected.extra.insert("vnc_encrypted".into(), "true".into());
    assert_eq!(now, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vnc_server_found_encrypted_isn_t_noted_on_a_host_that_now_goes_elsewhere() {
    let w = world(Vec::new());
    let id = w.host(Protocol::Vnc, 5901, None, None);
    let from = w.core.basis(&w.core.host(&id).unwrap());
    for (what, change) in [
        ("address", (|h: &mut Host| h.address = "192.0.2.10".into()) as fn(&mut Host)),
        ("port", |h| h.options.port = Some(5902)),
    ] {
        let mut h = w.core.host(&id).unwrap();
        let before = h.clone();
        change(&mut h);
        w.core.save_host(h).unwrap();
        let edited = w.core.host(&id).unwrap();
        w.core.note_vnc_encrypted(&id, &from).unwrap();
        assert_eq!(w.core.host(&id).unwrap(), edited, "{what}");
        w.core.save_host(before).unwrap();
    }
    // The same server written differently is the same server.
    let mut h = w.core.host(&id).unwrap();
    h.address = " LocalHost ".into();
    w.core.save_host(h).unwrap();
    w.core.note_vnc_encrypted(&id, &from).unwrap();
    assert!(w.core.host(&id).unwrap().extra.contains_key("vnc_encrypted"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vnc_host_removed_or_never_saved_isn_t_made_by_what_its_connection_found() {
    let w = world(Vec::new());
    let id = w.host(Protocol::Vnc, 5901, None, None);
    let from = w.core.basis(&w.core.host(&id).unwrap());
    w.core.remove_hosts(std::slice::from_ref(&id)).unwrap();
    w.core.note_vnc_encrypted(&id, &from).unwrap();
    assert!(w.core.store.get::<Host>(&id).unwrap().is_none());
    // One opened without saving (a quick connect): nothing saved for it either.
    let quick = Host {
        id: "not-saved".into(),
        address: "localhost".into(),
        protocol: Protocol::Vnc,
        ..Host::default()
    };
    let unsaved = w.core.basis(&quick);
    assert!(!unsaved.saved());
    w.core.note_vnc_encrypted(&quick.id, &unsaved).unwrap();
    assert!(w.core.store.get::<Host>("not-saved").unwrap().is_none());
    assert!(w.core.hosts().is_empty());
}

/// Opening a desktop notes when, never earlier than a time already saved, and nothing else of the host.
#[tokio::test(flavor = "multi_thread")]
async fn noting_when_a_host_was_used_keeps_the_rest_and_never_goes_back() {
    let w = world(Vec::new());
    let id = w.host(Protocol::Vnc, 5901, None, None);
    let mut h = w.core.host(&id).unwrap();
    h.last_used = 2_000;
    w.core.save_host(h).unwrap();
    w.core.note_used(&id, 1_000).unwrap();
    assert_eq!(w.core.host(&id).unwrap().last_used, 2_000);
    let mut h = w.core.host(&id).unwrap();
    h.label = "edited meanwhile".into();
    w.core.save_host(h).unwrap();
    w.core.note_used(&id, 3_000).unwrap();
    let now = w.core.host(&id).unwrap();
    assert_eq!((now.last_used, now.label.as_str()), (3_000, "edited meanwhile"));
    // Gone: stays gone.
    w.core.remove_hosts(std::slice::from_ref(&id)).unwrap();
    w.core.note_used(&id, 4_000).unwrap();
    assert!(w.core.store.get::<Host>(&id).unwrap().is_none());
}
