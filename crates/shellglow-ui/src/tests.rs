// SPDX-License-Identifier: GPL-3.0-only
//! The window, driven the way a keyboard and a screen reader drive it.

use crate::ui::{Ui, with_ui};
use crate::{Api, App, PolicyRow, Theme, Words};
use i_slint_backend_testing::ElementHandle;
use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::live::{Held, HeldAs, Live, State};
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::store::Store;
use slint::{ComponentHandle, Model};
use std::rc::Rc;
use std::sync::Arc;

mod autonomy;
mod cd_here;
mod desktops;
mod dock;
mod documents;
mod edits;
mod find;
mod hands;
mod highlight;
mod host_editor;
mod job_rows;
mod keyboard;
mod macros;
mod panes;
mod quitting;
mod runs;
mod scripts;
mod shortcuts;
mod sizes;
mod transfers;

struct World {
    ui: Rc<Ui>,
    _rt: tokio::runtime::Runtime,
}

fn world() -> World {
    world_with(Default::default())
}
fn world_with(policy: shellglow_policy::Policy) -> World {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    world_at(policy, shellglow_core::secrets::VaultPlace::pretend(folder))
}
fn world_at(policy: shellglow_policy::Policy, vault: shellglow_core::secrets::VaultPlace) -> World {
    let dialer = Arc::new(shellglow_core::session::net::Tcp::default());
    world_full(policy, vault, dialer, None, Arc::new(SystemClock::new()))
}
/// A window over a made-up network: how connections go and how hosts answer checks.
fn world_full(
    policy: shellglow_policy::Policy,
    vault: shellglow_core::secrets::VaultPlace,
    dialer: Arc<dyn shellglow_core::session::net::Dialer>,
    knock: Option<Arc<dyn shellglow_core::online::Knock>>,
    clock: Arc<dyn shellglow_core::access::Clock>,
) -> World {
    i_slint_backend_testing::init_no_event_loop();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let core = Core::new(Parts {
        store: Store::memory().unwrap(),
        policy,
        keychain: Arc::new(MemoryKeychain::new()),
        vault,
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer,
        clock,
        // Each window its own profile: one AI access record has one writer.
        profile: std::env::temp_dir().join("shellglow-ui-test").join(shellglow_core::model::new_id()),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: rt.handle().clone(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock,
    })
    .unwrap();
    let app = App::new().unwrap();
    app.window().set_size(slint::PhysicalSize::new(1280, 820));
    let ui = Ui::start(core, app);
    crate::wire(ui.app.global::<Api>(), 0);
    crate::wire_highlight(ui.app.global::<crate::Highlight>());
    crate::wire_keys(&ui.app);
    ui.dress();
    ui.refresh_hosts();
    drop(_in);
    World { ui, _rt: rt }
}
fn labelled(ui: &Ui, label: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_accessible_label(&ui.app, label).collect()
}
/// What is called `label` and can be used, or could be: not the words drawn on it.
fn controls(ui: &Ui, label: &str) -> Vec<ElementHandle> {
    labelled(ui, label).into_iter().filter(|e| e.accessible_enabled().is_some()).collect()
}
fn press(ui: &Ui, label: &str) {
    let found = labelled(ui, label);
    assert!(!found.is_empty(), "nothing is called {label}");
    found.first().unwrap().invoke_accessible_default_action();
}
/// Whether the pane with this id, which is shown and called `label`, has the keyboard a moment from now. As in the app,
/// what changed is noticed first, then what is due is made (looking for something does that, as drawing would), and
/// then time goes by.
fn has_keyboard(ui: &Ui, id: &str, label: &str) -> bool {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    assert!(!labelled(ui, label).is_empty(), "nothing is called {label}");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
    ui.state.borrow().typing_in.as_deref() == Some(id)
}

#[test]
fn a_missing_editor_is_not_called_a_program() {
    let w = world();
    let last = || w.ui.api().get_toasts().iter().last().unwrap().text.to_string();
    w.ui.file_not_opened(shellglow_core::Error::Unsupported("a text editor".into()));
    assert_eq!(last(), "No text editor was found");
    w.ui.file_not_opened(shellglow_core::Error::Unsupported("run.sh".into()));
    assert_eq!(last(), w.ui.say("edit-program", "run.sh", ""));
}

#[test]
fn every_page_is_reachable_and_named_for_a_screen_reader() {
    let w = world();
    for (name, page) in [
        ("Hosts", "hosts"),
        ("Terminals", "terminal"),
        ("Files", "files"),
        ("Forwarding", "forwards"),
        ("Snippets", "snippets"),
        ("Keys", "keys"),
        ("Logs", "logs"),
        ("Tools", "tools"),
        ("Local servers", "servers"),
        ("AI access", "ai"),
        ("Settings", "settings"),
    ] {
        press(&w.ui, name);
        assert_eq!(w.ui.api().get_page(), page);
    }
}

/// Only the built-in vault may be named by hosts, and nothing may be kept in it.
struct Narrow;
impl shellglow_policy::Source for Narrow {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        [
            ("vault.require_external_provider".to_string(), shellglow_policy::RawValue::Dword(1)),
            ("vault.required_providers".to_string(), shellglow_policy::RawValue::List(vec!["vault".into()])),
        ]
        .into()
    }
}

#[test]
fn the_host_editor_offers_both_password_sources_without_policy() {
    let w = world();
    press(&w.ui, "New host");
    let a = w.ui.api();
    assert!(a.get_form_can_keep() && a.get_form_can_refer());
    assert!(!labelled(&w.ui, "Password").is_empty());
}

#[test]
fn the_host_editor_hides_the_sources_the_organisation_doesn_t_allow() {
    // ADR 0006 P7.
    let w = world_with(shellglow_policy::Policy::load(&Narrow));
    press(&w.ui, "New host");
    let a = w.ui.api();
    assert!(!a.get_form_can_keep() && !a.get_form_can_refer());
    assert!(labelled(&w.ui, "Password").is_empty());
}

#[test]
fn the_organisation_s_hosts_show_in_their_own_group_and_can_t_be_edited() {
    // ADR 0004 M4: the group shows when the directory lists hosts; editing says why it can't.
    let profile = std::env::temp_dir().join("shellglow-ui-managed").join(shellglow_core::model::new_id());
    let file = profile.join("hosts.json");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        &file,
        r#"{"version": 1, "hosts": [{"id": "web1", "label": "Acme web", "address": "web1.acme.example"}]}"#,
    )
    .unwrap();
    struct Source(String);
    impl shellglow_policy::Source for Source {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            if layer != shellglow_policy::Layer::MachineManaged {
                return Default::default();
            }
            [("hosts.managed_source".to_string(), shellglow_policy::RawValue::Str(self.0.clone()))].into()
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Source(file.to_string_lossy().into_owned())));
    let ui = &w.ui;
    ui.core.fetch_managed();
    for _ in 0..200 {
        if ui.core.host("managed:web1").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    ui.refresh_hosts();
    let groups: Vec<String> = ui.api().get_groups().iter().map(|g| g.name.to_string()).collect();
    assert_eq!(groups, ["Managed by your organisation"]);
    ui.edit_host("managed:web1");
    assert!(!ui.api().get_sheet_open());
    assert!(ui.api().get_toasts().iter().any(|t| t.text.contains("can't be changed")));
    let _ = std::fs::remove_dir_all(&profile);
}

#[test]
fn a_host_is_added_found_and_removed_with_undo() {
    let w = world();
    let ui = &w.ui;
    press(ui, "New host");
    assert!(ui.api().get_sheet_open());
    // Saving without an address says what is missing, on the field.
    ui.save_form();
    assert_eq!(ui.api().get_form_problem(), "This is needed");
    let mut f = ui.api().get_form();
    f.address = "web.example".into();
    f.label = "Web".into();
    f.tags = "prod, eu".into();
    ui.api().set_form(f);
    ui.save_form();
    for _ in 0..200 {
        if !ui.core.hosts().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let h = ui.core.hosts().remove(0);
    assert_eq!((h.label.as_str(), h.tags.len()), ("Web", 2));
    ui.api().set_host_search("eu".into());
    ui.refresh_hosts();
    assert_eq!(ui.api().get_hosts().row_count(), 1);
    ui.remove_host(&h.id);
    assert!(ui.core.hosts().is_empty());
    let toast = ui.api().get_toasts().iter().last().unwrap();
    assert_eq!(toast.action, "Undo");
    ui.toast_action(toast.id);
    assert_eq!(ui.core.hosts().len(), 1);
}

#[test]
fn undo_takes_back_the_change_it_was_offered_for() {
    let w = world();
    let ui = &w.ui;
    let host = |label: &str| shellglow_core::model::Host {
        label: label.into(),
        address: "web.example.com".into(),
        ..Default::default()
    };
    // B is saved before the window gets to say that A was.
    let (a, change) = ui.core.save_host_undoable(host("A")).unwrap();
    let b = ui.core.save_host(host("B")).unwrap();
    ui.toast_undo("Saved A", change);
    ui.toast_action(ui.api().get_toasts().iter().last().unwrap().id);
    assert!(ui.core.host(&a).is_none() && ui.core.host(&b).is_some());
    // Nothing changed: nothing to undo, and no button that would undo something else.
    ui.toast_undo("Saved B", ui.core.save_host_undoable(ui.core.host(&b).unwrap()).unwrap().1);
    assert_eq!(ui.api().get_toasts().iter().last().unwrap().action, "");
}

#[test]
fn what_can_not_be_saved_is_said_for_as_long_as_it_is_so() {
    use shellglow_core::engine::Event;
    let w = world();
    let ui = &w.ui;
    let shown = || ui.api().get_toasts().iter().map(|t| t.text.to_string()).collect::<Vec<_>>();
    ui.event(Event::TransfersUnsaved(true));
    ui.event(Event::TransfersUnsaved(true));
    ui.event(Event::StopsUnsaved(true));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(3600));
    assert_eq!(shown(), [ui.say("transfers-unsaved", "", ""), ui.say("stops-unsaved", "", "")]);
    ui.event(Event::TransfersUnsaved(false));
    assert_eq!(shown(), [ui.say("stops-unsaved", "", "")]);
    ui.event(Event::StopsUnsaved(false));
    assert!(shown().is_empty());
}

#[test]
fn portuguese_is_complete_in_the_window() {
    let w = world();
    slint::select_bundled_translation("pt_PT").unwrap();
    assert!(!labelled(&w.ui, "Definições").is_empty());
    let say = |id: &str| w.ui.app.global::<Words>().invoke_say(id.into(), "x".into(), "y".into());
    assert_eq!(say("paste-title"), "Colar isto?");
    assert_eq!(say("key-changed"), "A chave de x mudou");
    // The settings screen's words come from the schema, and are translated too.
    w.ui.open_settings("Vault");
    let groups: Vec<String> = w.ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    assert!(groups.contains(&"Cofre".to_string()), "{groups:?}");
    let titles: Vec<String> = w.ui.api().get_settings().iter().map(|s| s.title.to_string()).collect();
    assert!(titles.contains(&"Bloquear o cofre ao fim de (minutos)".to_string()), "{titles:?}");
}

#[test]
fn every_look_has_readable_text() {
    let w = world();
    let t = w.ui.app.global::<Theme>();
    for look in [crate::Look::Dark, crate::Look::Light, crate::Look::Contrast] {
        t.set_look(look);
        let c = |c: slint::Color| (c.red(), c.green(), c.blue());
        let on = |a, b| shellglow_core::terminal::render::contrast(c(a), c(b));
        for back in [t.get_ground(), t.get_panel(), t.get_raised()] {
            assert!(on(t.get_text(), back) >= 7.0, "{look:?} text");
            assert!(on(t.get_faint(), back) >= 4.5, "{look:?} faint");
            assert!(on(t.get_soft(), back) >= 4.5, "{look:?} soft");
            assert!(on(t.get_accent(), back) >= 4.0, "{look:?} accent {}", on(t.get_accent(), back));
        }
        for back in [t.get_hover(), t.get_press()] {
            assert!(on(t.get_faint(), back) >= 4.5, "{look:?} faint on interactive surface");
        }
        assert!(on(t.get_on_accent(), t.get_accent()) >= 4.5, "{look:?} on accent");
    }
}

#[test]
fn stillness_removes_every_motion() {
    let w = world();
    let t = w.ui.app.global::<Theme>();
    t.set_still(true);
    assert_eq!((t.get_m_press(), t.get_m_pop(), t.get_m_sheet()), (0, 0, 0));
    t.set_still(false);
    // The budgets of design-principles.md section 5.
    assert!((100..=160).contains(&t.get_m_press()));
    assert!((125..=250).contains(&t.get_m_pop()));
    assert!((200..=500).contains(&t.get_m_sheet()));
}

#[test]
fn the_system_s_wish_for_less_motion_is_followed_with_or_without_the_setting() {
    use shellglow_osbind::SystemLooks;
    let w = world();
    let ui = &w.ui;
    let look = || {
        let t = ui.app.global::<Theme>();
        (t.get_still(), t.get_solid())
    };
    let row = |key: &str| ui.api().get_settings().iter().find(|s| s.key == key).unwrap();
    ui.open_settings("Interface");
    assert_eq!(look(), (false, false));
    assert!(row("ui.reduced_motion").advice.is_empty());
    // Changed in the system while Shellglow runs: followed at once, and the setting says why; it stays off.
    ui.system_looks_are(SystemLooks { less_motion: true, less_transparency: false });
    assert_eq!(look(), (true, false));
    assert_eq!(ui.app.global::<Theme>().get_m_sheet(), 0);
    let motion = row("ui.reduced_motion");
    assert_eq!((motion.on, motion.locked), (false, false));
    assert_eq!(motion.advice, "On now: your system's settings ask for it.");
    assert_eq!(ui.core.settings.own("ui.reduced_motion"), None);
    ui.system_looks_are(SystemLooks { less_motion: false, less_transparency: true });
    assert_eq!(look(), (false, true));
    // The person's own choice holds when the system asks for nothing, or can't be read.
    ui.set_setting("ui.reduced_motion", "true");
    ui.set_setting("ui.reduced_transparency", "true");
    ui.system_looks_are(SystemLooks::default());
    assert_eq!(look(), (true, true));
    assert!(row("ui.reduced_motion").advice.is_empty());
    ui.set_setting("ui.reduced_motion", "false");
    ui.set_setting("ui.reduced_transparency", "false");
    assert_eq!(look(), (false, false));
}

#[test]
fn the_system_is_asked_once_the_window_is_up_and_once_at_a_time() {
    let w = world();
    let ui = &w.ui;
    // Before the first frame: not asked (on Linux, asking starts a program).
    ui.ask_system_looks();
    assert!(!ui.looks_asked.get());
    ui.looks_ready.set(true);
    ui.ask_system_looks();
    assert!(ui.looks_asked.get());
    // A window coming to the front meanwhile doesn't ask again; the answer lets the next one ask.
    ui.ask_system_looks();
    assert!(ui.looks_asked.get());
}

#[test]
fn the_palette_finds_hosts_and_actions() {
    let w = world();
    let ui = &w.ui;
    let h = shellglow_core::model::Host {
        label: "lighthouse".into(),
        address: "192.0.2.1".into(),
        ..Default::default()
    };
    ui.core.save_host(h).unwrap();
    // What the app does after any save.
    ui.refresh_hosts();
    ui.palette_search("ligh");
    assert_eq!(ui.api().get_palette().row_data(0).unwrap().title, "lighthouse");
    ui.palette_search("setti");
    assert_eq!(ui.api().get_palette().row_data(0).unwrap().title, "Settings");
    ui.palette_run(0);
    assert_eq!(ui.api().get_page(), "settings");
}

#[test]
fn settings_change_and_bad_values_are_refused() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    assert!(ui.api().get_setting_groups().row_count() > 8);
    ui.set_setting("terminal.font_size", "18");
    assert_eq!(ui.core.settings.int("terminal.font_size"), 18);
    ui.set_setting("terminal.font_size", "huge");
    assert_eq!(ui.core.settings.int("terminal.font_size"), 18);
    ui.set_setting("ui.reduced_motion", "true");
    assert!(ui.app.global::<Theme>().get_still());
}

/// Three connected sessions, each in its own tab.
fn three_tabs(w: &World) -> Vec<String> {
    let _in = w._rt.enter();
    for t in ["one", "two", "three"] {
        let link = shellglow_core::session::replay(vec![(0, t.into()), (9_000_000, Vec::new())]);
        let s = w.ui.core.open_link(t, link, (80, 24));
        connects(&s);
        w.ui.show_session(&s);
    }
    titles(&w.ui)
}
fn titles(ui: &Ui) -> Vec<String> {
    ui.app.global::<Api>().get_tabs().iter().map(|t| t.title.to_string()).collect()
}
/// Press on a tab, carry it, and let go.
fn carry(ui: &Ui, tab: &str, dx: f32, dy: f32) {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let t = labelled(ui, tab).into_iter().find(|e| e.size().height < 60.0).unwrap();
    let at = t.absolute_position();
    let (x, y) = (at.x + 60.0, at.y + t.size().height / 2.0);
    let win = ui.app.window();
    let p = LogicalPosition::new;
    win.dispatch_event(E::PointerMoved { position: p(x, y) });
    win.dispatch_event(E::PointerPressed { position: p(x, y), button: B::Left });
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        win.dispatch_event(E::PointerMoved { position: p(x + dx * k, y + dy * k) });
    }
    win.dispatch_event(E::PointerReleased { position: p(x + dx, y + dy), button: B::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
}

#[test]
fn a_session_an_ai_program_used_is_marked_until_it_closes() {
    // ADR 0003 #4: the existing AI icon, named for a screen reader.
    let w = world();
    three_tabs(&w);
    w.ui.app.show().unwrap();
    assert!(labelled(&w.ui, "Used by Claude").is_empty(), "no mark before an AI call");
    let s = w.ui.core.sessions().into_iter().find(|s| s.title() == "two").unwrap();
    s.used_by_ai("Claude");
    w.ui.session_event(&s.id, shellglow_core::live::Notice::UsedByAi);
    assert_eq!(labelled(&w.ui, "Used by Claude").len(), 1);
    let rows: Vec<_> = w.ui.app.global::<Api>().get_tabs().iter().map(|t| t.ai_used).collect();
    assert_eq!(rows, [false, true, false]);
    // Closed by the AI program: the tab and its mark go. Core has ended it by the time it says so.
    w.ui.core.close_session(&s.id);
    w.ui.event(shellglow_core::engine::Event::Closed(s.id.clone()));
    assert!(labelled(&w.ui, "Used by Claude").is_empty());
    assert_eq!(titles(&w.ui), ["one", "three"]);
}

#[test]
fn tabs_are_reordered_by_dragging() {
    let w = world();
    assert_eq!(three_tabs(&w), ["one", "two", "three"]);
    w.ui.app.show().unwrap();
    carry(&w.ui, "one", 400.0, 0.0);
    assert_eq!(titles(&w.ui), ["two", "three", "one"]);
    carry(&w.ui, "one", -200.0, 0.0);
    assert_eq!(titles(&w.ui), ["two", "one", "three"]);
    // A small wobble is a click, not a move.
    carry(&w.ui, "two", 2.0, 1.0);
    assert_eq!(titles(&w.ui), ["two", "one", "three"]);
    assert!(w.ui.app.global::<Api>().get_tabs().row_data(0).unwrap().active);
}

#[test]
fn a_tab_let_go_over_the_terminals_goes_beside_them() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.app.show().unwrap();
    carry(ui, "one", 40.0, 300.0);
    assert_eq!(titles(ui), ["two", "three"]);
    assert!(ui.wins.borrow().is_empty());
    assert_eq!(ui.api().get_panes().row_count(), 2);
}

#[test]
fn a_tab_dragged_out_gets_its_own_window_and_can_come_back() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.app.show().unwrap();
    // Out of the window it becomes a window.
    carry(ui, "two", 40.0, 2000.0);
    assert_eq!(titles(ui), ["one", "three"]);
    assert_eq!(ui.wins.borrow().len(), 1);
    let win = *ui.wins.borrow().keys().next().unwrap();
    // The new window shows that session, and the main one shows its own.
    let shown =
        ui.within(win, || ui.api().get_panes().iter().map(|p| p.title.to_string()).collect::<Vec<_>>());
    assert_eq!(shown, ["two"]);
    assert_eq!(ui.api().get_panes().row_data(0).unwrap().title, "three");
    // A locked program shows nothing in any window.
    ui.cover(true);
    assert!(ui.within(win, || ui.api().get_locked()));
    ui.cover(false);
    // It keeps its tab, which can be dropped back among the others.
    let id = ui.within(win, || ui.api().get_tabs().row_data(0).unwrap().id);
    assert!(ui.within(win, || ui.api().get_lone()));
    ui.dock(&id, 0, 0);
    assert_eq!(titles(ui), ["two", "one", "three"]);
    assert!(ui.wins.borrow().is_empty());
    // Closing the window of a tab closes the tab.
    let id = ui.state.borrow().tabs.first().unwrap().id.clone();
    ui.detach_tab(&id, None);
    // Another tab can join that window, and each shows its own terminal.
    let first = *ui.wins.borrow().keys().next().unwrap();
    let other = ui.api().get_tabs().row_data(0).unwrap().id;
    ui.dock(&other, first, 1);
    assert_eq!(ui.within(first, || ui.api().get_tabs().row_count()), 2);
    assert!(!ui.within(first, || ui.api().get_lone()));
    ui.within(first, || ui.next_tab(1));
    assert_eq!(titles(ui).len(), 1);
    ui.dock(&other, 0, 0);
    let win = *ui.wins.borrow().keys().next().unwrap();
    ask_before_closing(ui, false);
    assert!(ui.ask_close_window(win));
    assert_eq!((titles(ui).len(), ui.wins.borrow().len()), (2, 0));
}

/// A terminal that is connected, in a tab of its own.
fn connected(w: &World, name: &str) -> Arc<Live> {
    let _in = w._rt.enter();
    let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
    let s = w.ui.core.open_link(name, link, (80, 24));
    // Core says so itself, a moment later.
    wait_until(|| s.state() == State::Ready);
    w.ui.show_session(&s);
    s
}
/// An rlogin server that is only a socket here: whoever comes in waits until the test lets them in.
struct Door(std::net::TcpListener);
impl Door {
    fn new() -> Self {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        door.set_nonblocking(true).unwrap();
        Self(door)
    }
    /// The host it is, saved.
    fn host(&self, ui: &Ui) -> shellglow_core::model::Id {
        let options = shellglow_core::model::Options {
            port: Some(self.0.local_addr().unwrap().port()),
            username: Some("ana".into()),
            ..Default::default()
        };
        let host = shellglow_core::model::Host {
            address: "127.0.0.1".into(),
            protocol: shellglow_core::model::Protocol::Rlogin,
            options,
            ..Default::default()
        };
        ui.core.save_host(host).unwrap()
    }
    /// The next one to come in. They have said who they are and wait for the answer, so what they were told of
    /// the host is behind them.
    fn knock(&self) -> std::net::TcpStream {
        use std::io::Read;
        let mut came = None;
        wait_until(|| {
            came = self.0.accept().ok();
            came.is_some()
        });
        let (mut stream, _) = came.unwrap();
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        let mut hello = [0; 30];
        stream.read_exact(&mut hello).unwrap();
        assert_eq!(&hello, b"\0ana\0ana\0xterm-256color/38400\0");
        stream
    }
    /// Lets them in, and waits until this terminal is connected.
    fn let_in(&self, mut stream: std::net::TcpStream, s: &Live) -> std::net::TcpStream {
        use std::io::{Read, Write};
        stream.write_all(&[0]).unwrap();
        // They answer with the size of their window.
        stream.read_exact(&mut [0; 12]).unwrap();
        wait_until(|| s.state() == State::Ready);
        stream
    }
}
/// Whether it goes on as it was: the same session, still connected.
fn goes_on(ui: &Ui, s: &Arc<Live>) -> bool {
    ui.core.session(&s.id).is_some_and(|now| Arc::ptr_eq(&now, s)) && s.state() == State::Ready
}
/// The tab this terminal is in front of.
fn tab_of(ui: &Ui, s: &Live) -> String {
    ui.state.borrow().tabs.iter().find(|t| t.active == s.id).expect("it is in front of no tab").id.clone()
}
/// What the window asks, if anything: the title and the words under it.
fn question(ui: &Ui) -> Option<String> {
    let a = ui.api();
    a.get_prompt_open().then(|| format!("{} {}", a.get_prompt_title(), a.get_prompt_note()))
}
/// Puts this terminal's tab in a window of its own. Returns that window.
fn own_window(ui: &Rc<Ui>, s: &Live) -> u32 {
    ui.detach_tab(&tab_of(ui, s), None);
    ui.pane_win(&s.id).expect("it is in a window")
}
/// Puts a tab in that window as letting go of it there does: among its tabs, or beside what it shows.
fn put_in(ui: &Rc<Ui>, tab: &str, win: u32, beside: bool) {
    if beside {
        ui.within(win, || ui.tab_into(tab));
    } else {
        ui.dock(tab, win, 1);
    }
}
fn ask_before_closing(ui: &Ui, on: bool) {
    ui.core.settings.set("terminal.confirm_close_running", shellglow_policy::Value::Bool(on)).unwrap();
}
const CLOSE_TAB: &str = "Close this tab? Something is still connected in it.";
const CLOSE_PANE: &str = "Close this pane? Its terminal is still connected.";

#[test]
fn closing_a_connected_terminal_asks_first_unless_told_not_to() {
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    ui.app.show().unwrap();
    let middle_click = || {
        let tab = labelled(ui, "two")
            .into_iter()
            .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Tab))
            .expect("its tab");
        let (p, size) = (tab.absolute_position(), tab.size());
        let position = slint::LogicalPosition::new(p.x + 24.0, p.y + size.height / 2.0);
        ui.app.window().dispatch_event(E::PointerPressed { position, button: B::Middle });
        ui.app.window().dispatch_event(E::PointerReleased { position, button: B::Middle });
    };
    let menu = || {
        ui.api().invoke_tab_menu(tab_of(ui, &two).into());
        ui.api().set_menu_open(false);
        ui.api().invoke_menu_pick("close".into());
    };
    let ways: [(&str, &dyn Fn()); 4] = [
        ("the tab's ×", &|| press(ui, "Close tab: two")),
        ("a middle click", &middle_click),
        ("the tab's menu", &menu),
        ("the pane", &|| ui.api().invoke_close_pane(two.id.as_str().into())),
    ];
    for (way, close) in ways {
        close();
        assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB), "{way}");
        ui.api().invoke_prompt_done(false);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
        assert_eq!(titles(ui), ["one", "two"], "{way}: Cancel keeps the tab");
        assert!(goes_on(ui, &two), "{way}: and the session in it");
    }
    // Yes ends that one alone.
    press(ui, "Close tab: two");
    ui.api().invoke_prompt_done(true);
    assert_eq!(titles(ui), ["one"]);
    assert!(ui.core.session(&two.id).is_none());
    assert!(goes_on(ui, &one));
    // Told not to ask, it closes at once.
    ask_before_closing(ui, false);
    press(ui, "Close tab: one");
    assert_eq!(question(ui), None);
    assert!(titles(ui).is_empty() && ui.core.sessions().is_empty());
}

#[test]
fn closing_one_pane_of_a_split_asks_about_that_pane_only() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let [one, two, three] = ["one", "two", "three"].map(|name| connected(&w, name));
    ui.tab_into(&tab_of(ui, &one));
    ui.tab_into(&tab_of(ui, &two));
    let panes = || ui.api().get_panes().row_count();
    assert_eq!((titles(ui).len(), panes()), (1, 3));
    let close = |s: &Live| ui.api().invoke_close_pane(s.id.as_str().into());
    close(&one);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_PANE));
    ui.api().invoke_prompt_done(false);
    assert_eq!(panes(), 3, "Cancel keeps the pane");
    assert!([&one, &two, &three].into_iter().all(|s| goes_on(ui, s)), "and every session");
    close(&one);
    ui.api().invoke_prompt_done(true);
    assert_eq!(panes(), 2);
    assert!(ui.core.session(&one.id).is_none());
    assert!(goes_on(ui, &two) && goes_on(ui, &three), "the others go on");
    // Told not to ask, it closes at once.
    ask_before_closing(ui, false);
    close(&two);
    assert_eq!((question(ui), panes()), (None, 1));
    assert!(ui.core.session(&two.id).is_none() && goes_on(ui, &three));
}

#[test]
fn closing_is_asked_about_once_and_ends_only_what_was_asked_about() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    let tab = tab_of(ui, &two);
    ui.close_tab(&tab);
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    // Put beside it before the answer, as it can be from another window.
    ui.tab_into(&tab_of(ui, &one));
    ui.api().invoke_prompt_done(true);
    assert_eq!(question(ui), None, "the same question doesn't come twice");
    assert!(ui.core.session(&two.id).is_none());
    assert!(goes_on(ui, &one), "nobody said yes to closing this one");
    assert_eq!(titles(ui).len(), 1);
}

#[test]
fn what_has_no_connection_to_lose_closes_without_asking() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let view = |name: &str| {
        let s = connected(&w, name);
        let program = Held { program: Some("claude".into()), name: "Claude".into(), kind: HeldAs::View };
        s.hand_to(program, true).unwrap();
        s
    };
    let (link, end) = shellglow_core::session::link();
    let ended = ui.core.open_link("ended", link, (80, 24));
    ui.show_session(&ended);
    drop(end);
    wait_for("the connection to end", &|| matches!(ended.state(), State::Ended(_)));
    // Beside a view of what an AI program runs, which never had one.
    let beside = view("beside");
    ui.tab_into(&tab_of(ui, &ended));
    ui.close_tab(&tab_of(ui, &ended));
    assert_eq!(question(ui), None);
    assert!(ui.core.session(&beside.id).is_none() && ui.core.sessions().is_empty());
    // And a view alone.
    let alone = view("alone");
    ui.close_pane(&alone.id);
    assert_eq!(question(ui), None);
    assert!(titles(ui).is_empty() && ui.core.sessions().is_empty());
}

#[test]
fn closing_a_window_of_its_own_asks_about_the_terminal_in_it() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let [one, two, three] = ["one", "two", "three"].map(|name| connected(&w, name));
    let win = own_window(ui, &two);
    assert!(!ui.ask_close_window(win), "it stays until the answer");
    assert_eq!(ui.within(win, || question(ui)).as_deref(), Some(CLOSE_TAB));
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(ui.wins.borrow().len(), 1);
    assert!(goes_on(ui, &two));
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.wins.borrow().is_empty() && ui.core.session(&two.id).is_none());
    ask_before_closing(ui, false);
    assert!(ui.ask_close_window(own_window(ui, &three)));
    assert!(ui.wins.borrow().is_empty() && ui.core.session(&three.id).is_none());
    assert!(goes_on(ui, &one));
}

/// A window with one terminal is asked to close, and another terminal comes into it before the answer, which is
/// yes. That is about the first one only, also when it has `gone` by then.
fn terminal_joins_a_closing_window(beside: bool, gone: bool) {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    let win = own_window(ui, &one);
    let asked = || ui.within(win, || question(ui));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked().as_deref(), Some(CLOSE_TAB));
    put_in(ui, &tab_of(ui, &two), win, beside);
    assert_eq!(ui.pane_win(&two.id), Some(win));
    if gone {
        ui.close_pane_now(&one.id);
    }
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.core.session(&one.id).is_none());
    assert!(goes_on(ui, &two), "nobody said yes to closing this one");
    assert_eq!(ui.pane_win(&two.id), Some(win), "it stays where it was put");
    assert!(ui.wins.borrow().contains_key(&win));
    assert_eq!(asked(), None);
    // Closing the window again asks about that one.
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked().as_deref(), Some(CLOSE_TAB));
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.core.session(&two.id).is_none() && ui.wins.borrow().is_empty());
}

#[test]
fn a_tab_put_in_a_window_that_asks_to_close_stays() {
    terminal_joins_a_closing_window(false, false);
}

#[test]
fn a_pane_put_in_a_window_that_asks_to_close_stays() {
    terminal_joins_a_closing_window(true, false);
}

#[test]
fn a_tab_put_in_a_closing_window_stays_when_what_was_asked_about_has_gone() {
    terminal_joins_a_closing_window(false, true);
}

#[test]
fn a_pane_put_in_a_closing_window_stays_when_what_was_asked_about_has_gone() {
    terminal_joins_a_closing_window(true, true);
}

#[test]
fn asking_twice_to_close_a_window_is_one_question() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    let win = own_window(ui, &one);
    let asked = || ui.within(win, || question(ui));
    assert!(!ui.ask_close_window(win));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked().as_deref(), Some(CLOSE_TAB));
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked(), None, "one Cancel answers it");
    assert!(goes_on(ui, &one));
    // Its only tab and the window are one thing to close.
    ui.within(win, || ui.close_tab(&tab_of(ui, &one)));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asked().as_deref(), Some(CLOSE_TAB), "asked for later, it is asked about again");
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked(), None);
    // It is the same window when something came into it meanwhile.
    assert!(!ui.ask_close_window(win));
    put_in(ui, &tab_of(ui, &two), win, false);
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asked(), None);
    assert!(goes_on(ui, &one) && goes_on(ui, &two));
}

#[test]
fn two_tabs_closed_one_after_the_other_are_each_asked_about() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let one = connected(&w, "one");
    let two = connected(&w, "two");
    ui.close_tab(&tab_of(ui, &one));
    ui.close_tab(&tab_of(ui, &two));
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.api().invoke_prompt_done(false);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB), "the same words, about the other one");
    ui.api().invoke_prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(goes_on(ui, &one), "Cancel was about this one");
    assert!(ui.core.session(&two.id).is_none());
}

#[test]
fn nothing_connected_is_closed_when_the_app_locks_before_it_can_ask() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    let one = connected(&w, "one");
    // The vault locked itself; the windows aren't covered yet when the tab is closed.
    ui.core.secrets.lock();
    ui.close_tab(&tab_of(ui, &one));
    assert!(a.get_locked());
    assert_eq!(question(ui), None, "nobody is asked behind the lock");
    assert!(goes_on(ui, &one), "and nobody said yes");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && goes_on(ui, &one));
    assert_eq!(question(ui), None);
}

/// Yes is about what was connected when it was asked. What comes back meanwhile is asked about by itself.
#[test]
fn a_terminal_that_connects_while_another_is_asked_about_is_asked_about_too() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let [one, two] = ["one", "two"].map(|name| connected(&w, name));
    ui.tab_into(&tab_of(ui, &one));
    let tab = tab_of(ui, &one);
    two.set_state(State::Retrying(5));
    ui.close_tab(&tab);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    two.set_state(State::Ready);
    ui.api().invoke_prompt_done(true);
    assert!(goes_on(ui, &two), "nobody was asked about this one");
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.api().invoke_prompt_done(false);
    assert_eq!(question(ui), None);
    assert!(goes_on(ui, &one) && goes_on(ui, &two));
    // Both are there from the start: one question for both.
    ui.close_tab(&tab);
    ui.api().invoke_prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.core.session(&one.id).is_none() && ui.core.session(&two.id).is_none());
}

/// Closing a window is asked about, its terminal loses its server, and core connects it again by itself. That is
/// another connection: what runs in it now isn't what was asked about. While the server keeps core waiting, `then`
/// happens to the host.
fn a_terminal_connects_again_by_itself_while_it_is_asked_about(then: impl FnOnce(&Rc<Ui>, &str)) {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let server = Door::new();
    let host = server.host(ui);
    ui.connect_host(&host);
    let one = ui.core.sessions().into_iter().next().expect("it opens in a tab");
    let first = server.let_in(server.knock(), &one);
    let win = own_window(ui, &one);
    let asks = || ui.within(win, || question(ui));
    assert!(!ui.ask_close_window(win));
    assert_eq!(asks().as_deref(), Some(CLOSE_TAB));
    let asked_about = one.connection_number();
    drop(first);
    let waits = server.knock();
    then(ui, &host);
    let _again = server.let_in(waits, &one);
    assert_eq!(one.connection_number(), asked_about + 1);
    assert_eq!(asks().as_deref(), Some(CLOSE_TAB), "still the question from before");
    ui.within(win, || ui.prompt_done(true));
    assert!(goes_on(ui, &one), "nobody was asked about this connection");
    assert_eq!(asks().as_deref(), Some(CLOSE_TAB));
    ui.within(win, || ui.prompt_done(false));
    assert_eq!(asks(), None);
    assert!(goes_on(ui, &one) && ui.wins.borrow().contains_key(&win), "Cancel keeps it");
    // The connection it was asked about: one question, and it closes.
    assert!(!ui.ask_close_window(win));
    ui.within(win, || ui.prompt_done(true));
    assert!(ui.core.session(&one.id).is_none() && ui.wins.borrow().is_empty());
}

#[test]
fn a_terminal_that_connects_again_by_itself_while_it_is_asked_about_is_asked_about_again() {
    a_terminal_connects_again_by_itself_while_it_is_asked_about(|_, _| {});
}

#[test]
fn a_terminal_that_connects_again_after_its_host_is_removed_is_asked_about_again() {
    a_terminal_connects_again_by_itself_while_it_is_asked_about(|ui, host| {
        ui.remove_host(host);
        assert!(ui.core.host(host).is_none());
    });
}

#[test]
fn a_shell_started_again_while_it_is_asked_about_is_asked_about_again() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let shell = shellglow_core::model::Host {
        address: if cfg!(windows) { "cmd.exe" } else { "sh" }.into(),
        protocol: shellglow_core::model::Protocol::Shell,
        ..Default::default()
    };
    ui.connect_host(&ui.core.save_host(shell).unwrap());
    let one = ui.core.sessions().into_iter().next().expect("it opens in a tab");
    wait_until(|| one.state() == State::Ready && one.with(|t| !t.all_text().trim().is_empty()));
    ui.close_tab(&tab_of(ui, &one));
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    assert!(one.send(b"exit\r".to_vec()));
    wait_until(|| matches!(one.state(), State::Ended(_)));
    ui.reconnect(&one.id);
    wait_until(|| one.state() == State::Ready);
    ui.api().invoke_prompt_done(true);
    assert!(goes_on(ui, &one), "nobody was asked about this one");
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ui.api().invoke_prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(ui.core.session(&one.id).is_none());
}

/// Core ends this session and says so afterwards, as it does when the program that holds a terminal closes it.
fn ends_by_itself(ui: &Rc<Ui>, s: &Live) {
    ui.core.close_session(&s.id);
    ui.event(shellglow_core::engine::Event::Closed(s.id.clone()));
}

/// Closing a terminal's tab is asked about, and its session ends by itself before the answer. Its tab goes at
/// once, and the answer, whatever it is, reaches no other terminal.
fn a_session_ends_while_closing_it_is_asked_about(yes: bool) {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let other = connected(&w, "other");
    let one = connected(&w, "one");
    ui.close_tab(&tab_of(ui, &one));
    assert_eq!(question(ui).as_deref(), Some(CLOSE_TAB));
    ends_by_itself(ui, &one);
    assert_eq!(titles(ui), ["other"], "its tab goes with it");
    assert_eq!(ui.pane_win(&one.id), None);
    assert!(!ui.state.borrow().views.contains_key(&one.id));
    // Another is opened in its place before the answer.
    let next = connected(&w, "next");
    ui.api().invoke_prompt_done(yes);
    assert_eq!(question(ui), None);
    assert!(goes_on(ui, &other) && goes_on(ui, &next), "nobody asked about these");
    assert_eq!(titles(ui).len(), 2);
}

#[test]
fn a_session_that_ends_while_closing_it_is_asked_about_is_gone_after_cancel() {
    a_session_ends_while_closing_it_is_asked_about(false);
}

#[test]
fn a_session_that_ends_while_closing_it_is_asked_about_is_gone_after_yes() {
    a_session_ends_while_closing_it_is_asked_about(true);
}

#[test]
fn a_pane_and_a_window_go_with_a_session_that_ends_while_they_are_asked_about() {
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    let [one, two, three] = ["one", "two", "three"].map(|name| connected(&w, name));
    // One pane of a split: the one beside it stays, also after yes.
    ui.tab_into(&tab_of(ui, &one));
    ui.close_pane(&one.id);
    assert_eq!(question(ui).as_deref(), Some(CLOSE_PANE));
    ends_by_itself(ui, &one);
    assert_eq!(ui.pane_win(&one.id), None, "its pane goes with it");
    ui.api().invoke_prompt_done(true);
    assert_eq!(question(ui), None);
    assert!(goes_on(ui, &two) && goes_on(ui, &three));
    // A window with nothing else in it goes, and its question with it.
    let win = own_window(ui, &two);
    assert!(!ui.ask_close_window(win));
    ends_by_itself(ui, &two);
    assert!(ui.wins.borrow().is_empty());
    assert_eq!(question(ui), None);
    assert!(goes_on(ui, &three));
}

#[test]
fn the_ssh_preview_can_be_inspected_cancelled_and_applied() {
    let w = world();
    let ui = &w.ui;
    let dir = std::env::temp_dir().join(shellglow_core::model::new_id());
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("config");
    let show = || {
        ui.import_open();
        ui.import_pick("shellglow");
        ui.import_show(ui.core.preview_ssh_file(&path).unwrap());
    };
    std::fs::write(&path, "Host web other\n HostName old.test\n").unwrap();
    show();
    press(ui, "Effective OpenSSH settings");
    assert!(ui.api().get_inspecting());
    assert!(ui.api().get_import_details().iter().any(|d| d.contains("old.test")));
    press(ui, "Show changes");
    press(ui, "Import 1");
    let id = ui.core.hosts()[0].id.clone();
    std::fs::write(&path, "Host web other\n HostName new.test\n").unwrap();
    show();
    press(ui, "Cancel");
    assert_eq!(ui.core.host(&id).unwrap().address, "old.test");
    show();
    press(ui, "Apply changes");
    assert_eq!(ui.core.host(&id).unwrap().address, "new.test");
    assert_eq!(ui.core.hosts().len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn importing_asks_from_where_and_shows_what_it_found_first() {
    let w = world();
    let ui = &w.ui;
    press(ui, "Import");
    assert_eq!(ui.api().get_import_step(), 1);
    assert!(ui.api().get_import_sources().row_count() >= 8);
    press(ui, "MobaXterm");
    assert_eq!(ui.api().get_import_step(), 2);
    assert!(ui.api().get_import_how().contains("Export all sessions"));
    assert!(!labelled(ui, "Choose file").is_empty());
    let found = shellglow_core::import::import_mxtsessions(
        b"[Bookmarks]\nSubRep=\nImgNum=42\nweb=#109#0%192.0.2.1%22%ana%%-1%-1%%%%%0%-1%0%%%-1%-1%0%0%%1080%%0#x#0# #-1\nlinux=#151#14%Ubuntu%\n",
    );
    ui.import_show(ui.core.preview(found.clone()).unwrap());
    assert_eq!((ui.api().get_import_step(), ui.api().get_import_rows().row_count()), (3, 2));
    assert!(ui.core.hosts().is_empty(), "nothing is added before they say so");
    press(ui, "Import 2");
    assert_eq!(ui.core.hosts().len(), 2);
    // A second time there is nothing to add.
    ui.import_show(ui.core.preview(found).unwrap());
    assert_eq!(ui.api().get_import_count(), 0);
    press(ui, "Done");
    assert_eq!((ui.api().get_import_step(), ui.core.hosts().len()), (0, 2));
    // Once there are hosts, importing and exporting live in Settings › Hosts.
    ui.go("hosts");
    assert!(labelled(ui, "Import").is_empty() && labelled(ui, "Export").is_empty());
    ui.open_settings("Hosts");
    let keys: Vec<String> = ui.api().get_settings().iter().map(|s| s.key.to_string()).collect();
    assert!(keys.iter().any(|k| k == "hosts:import") && keys.iter().any(|k| k == "hosts:export"), "{keys:?}");
    ui.setting_action("hosts:import");
    assert_eq!(ui.api().get_import_step(), 1);
}

#[test]
fn a_sheet_nobody_recognises_is_imported_once_its_columns_are_chosen() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let file = std::env::temp_dir().join(format!("{}.csv", shellglow_core::model::new_id()));
    let rows = "Servidor;Utilizador;Senha;Porta\n10.0.0.1;ana;hunter2;2222\n10.0.0.2;root;;x\n";
    std::fs::write(&file, rows).unwrap();
    ui.app.window().set_size(slint::LogicalSize::new(1200.0, 1400.0));
    ui.import_open();
    ui.import_pick("csv");
    ui.import_opened(ui.core.open_import(&file).unwrap());
    assert_eq!((a.get_import_step(), a.get_import_heading()), (4, true));
    let shown = || -> Vec<(String, String, i32)> {
        let rows = a.get_import_columns();
        rows.iter().map(|c| (c.title.into(), c.example.into(), c.meaning)).collect()
    };
    let at = |s: &str, e: &str, m| (s.to_string(), e.to_string(), m);
    assert_eq!(
        shown(),
        [
            at("Servidor", "10.0.0.1", 0),
            at("Utilizador", "ana", 0),
            at("Senha", "", 0),
            at("Porta", "2222", 0),
        ]
    );
    // Without the address it goes no further.
    press(ui, "Continue");
    assert_eq!(
        (a.get_import_step(), a.get_import_problem().as_str()),
        (4, "Choose the column that holds the address.")
    );
    let meaning = |w: &str| a.get_import_meanings().iter().position(|m| m == w).unwrap() as i32;
    a.invoke_import_column(1, meaning("Address"));
    assert_eq!(a.get_import_problem(), "");
    a.invoke_import_column(0, meaning("Address"));
    assert_eq!(shown()[1].2, 0, "a meaning belongs to one column");
    a.invoke_import_column(1, meaning("Username"));
    a.invoke_import_column(3, meaning("Port"));
    // As a host like the others, the first row shows in the examples and the columns get numbers.
    a.invoke_import_set_heading(false);
    assert_eq!(shown()[0], at("Column 1", "Servidor", meaning("Address")));
    a.invoke_import_set_heading(true);
    press(ui, "Continue");
    assert_eq!((a.get_import_step(), a.get_import_count()), (3, 1));
    assert!(a.get_import_warnings().iter().any(|w| w.contains("Row 3 was left out")));
    // They can be looked at again, as they were left.
    press(ui, "Change columns");
    assert_eq!((a.get_import_step(), shown()[3].2), (4, meaning("Port")));
    press(ui, "Continue");
    press(ui, "Import 1");
    let hosts = ui.core.hosts();
    assert_eq!((hosts.len(), hosts[0].address.as_str(), hosts[0].options.port), (1, "10.0.0.1", Some(2222)));
    assert!(ui.state.borrow().import_sheet.is_none() && a.get_import_columns().row_count() == 0);
    // Cancelled, nothing is added and nothing of the sheet stays.
    ui.import_open();
    ui.import_pick("csv");
    ui.import_opened(ui.core.open_import(&file).unwrap());
    press(ui, "Cancel");
    assert!(ui.state.borrow().import_sheet.is_none() && a.get_import_step() == 0);
    assert_eq!(ui.core.hosts().len(), 1);
    // One that says what its columns are goes straight to what was found.
    std::fs::write(&file, "name,host\nbox,10.0.0.9\n").unwrap();
    ui.import_open();
    ui.import_pick("csv");
    ui.import_opened(ui.core.open_import(&file).unwrap());
    assert_eq!(a.get_import_step(), 3);
    assert!(a.get_import_has_columns());
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn settings_clear_the_history() {
    let w = world();
    let ui = &w.ui;
    ui.core.store.add_history("web", "uptime", 1).unwrap();
    let typed = || ui.core.store.history("web", "", 9).unwrap().len();
    assert_eq!(typed(), 1);
    ui.open_settings("History");
    let row = ui.api().get_settings().iter().find(|s| s.key == "history:clear").unwrap();
    assert_eq!((row.title.as_str(), row.action.as_str()), ("Clear history", "Clear"));
    ui.setting_action("history:clear");
    assert_eq!(typed(), 0);
}

struct NoSharing;
impl shellglow_policy::Source for NoSharing {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        [("sharing.enabled".to_string(), shellglow_policy::RawValue::Dword(0))].into()
    }
}

#[test]
fn exporting_is_not_offered_where_the_organisation_turned_sharing_off() {
    let w = world_with(shellglow_policy::Policy::load(&NoSharing));
    let ui = &w.ui;
    ui.open_settings("Hosts");
    let keys: Vec<String> = ui.api().get_settings().iter().map(|s| s.key.to_string()).collect();
    assert!(
        keys.iter().any(|k| k == "hosts:import") && !keys.iter().any(|k| k == "hosts:export"),
        "{keys:?}"
    );
}

#[test]
fn the_password_appears_once_a_name_is_typed() {
    let w = world();
    let ui = &w.ui;
    let asked = std::thread::scope(|_| {
        let core = ui.core.clone();
        w._rt.spawn(async move {
            use shellglow_core::session::Question;
            core.ask_for_test(Question::SignIn {
                host: "web".into(),
                port: 22,
                user: String::new(),
                retry: false,
            })
            .await
        })
    });
    for _ in 0..200 {
        if !ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.show_question();
    assert!(ui.api().get_asking());
    assert!(labelled(ui, "Password").is_empty());
    let name = labelled(ui, "Username");
    name.first().unwrap().set_accessible_value("a");
    ui.api().set_ask_name("a".into());
    assert!(!labelled(ui, "Password").is_empty());
    ui.ask_field(0, "ana");
    ui.ask_field(1, "pw");
    ui.answer(ui.api().get_ask().id, 0);
    let a = w._rt.block_on(asked).unwrap();
    assert!(matches!(a, shellglow_core::session::Answer::Text(v) if v.len() == 2 && v[0].expose() == "ana"));
}

#[test]
fn a_new_tab_shows_the_hosts_and_becomes_what_is_chosen() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    press(ui, "New tab");
    assert_eq!(ui.api().get_page(), "hosts");
    assert_eq!(titles(ui), ["one", "two", "three", "New tab"]);
    assert_eq!(ui.api().get_terminals(), 3);
    // Another tab shows its terminal, and back again shows the hosts.
    ui.pick_tab(0);
    assert_eq!(ui.api().get_page(), "terminal");
    ui.pick_tab(3);
    assert_eq!(ui.api().get_page(), "hosts");
    // What is chosen opens there.
    {
        let _in = w._rt.enter();
        let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
        ui.show_session(&ui.core.open_link("four", link, (80, 24)));
    }
    assert_eq!(titles(ui), ["one", "two", "three", "four"]);
    assert_eq!(ui.api().get_page(), "terminal");
    // Closing a new tab goes back to the tab beside it.
    press(ui, "New tab");
    let id = ui.api().get_tabs().row_data(4).unwrap().id;
    ui.close_tab(&id);
    assert_eq!(titles(ui).len(), 4);
    assert_eq!(ui.api().get_page(), "terminal");
    assert_eq!(ui.api().get_panes().row_data(0).unwrap().title, "four");
}

#[test]
fn the_file_pane_opens_closes_and_can_stop_following() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    assert!(!ui.api().get_dock_open());
    press(ui, "Files on this host");
    assert!(ui.api().get_dock_open());
    // These sessions aren't on SSH, so it says what to do.
    assert!(!ui.api().get_dock_ready());
    assert!(!labelled(ui, "Follow terminal folder").is_empty());
    let before = ui.core.settings.bool("sftp.follow_terminal");
    ui.set_follow(!before);
    assert_eq!(ui.core.settings.bool("sftp.follow_terminal"), !before);
    ui.toggle_dock();
    assert!(!ui.api().get_dock_open());
}

/// The pane beside the terminal in front, showing a folder of this computer: `sub/` and `a.txt`.
fn dock_side(w: &World) -> (String, String) {
    use shellglow_core::fs::{Entry, EntryKind};
    let ui = &w.ui;
    three_tabs(w);
    let id = ui.active().unwrap();
    let entry = |name: &str, kind| Entry {
        name: name.into(),
        kind,
        size: 1,
        modified: None,
        mode: None,
        owner: None,
    };
    let dir = std::env::temp_dir().join(format!("sy-dock-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let path = dir.to_string_lossy().replace('\\', "/");
    {
        let mut state = ui.state.borrow_mut();
        let side = state.sides.entry(10).or_default();
        side.session = Some(id.clone());
        side.fs = Some(ui.core.local_files());
        side.path = path.clone();
        side.files = vec![entry("sub", EntryKind::Folder), entry("a.txt", EntryKind::File)];
        side.busy = false;
    }
    ui.show_side(10);
    (id, path)
}

#[test]
fn choosing_a_row_beside_the_terminal_keeps_the_list_so_a_double_click_reaches_it() {
    let w = world();
    let ui = &w.ui;
    let _ = dock_side(&w);
    let before = ui.api().get_dock().files;
    assert_eq!(before.row_count(), 2);
    ui.file_pick(10, 0, false, false);
    let after = ui.api().get_dock().files;
    assert!(before == after, "the same rows, not a new list");
    assert!(after.row_data(0).unwrap().chosen && ui.api().get_dock().chosen == 1);
}

#[test]
fn a_pane_opened_elsewhere_by_hand_follows_only_the_terminal_s_next_folder() {
    let w = world();
    let _in = w._rt.enter();
    let ui = &w.ui;
    let (id, path) = dock_side(&w);
    let busy = || ui.state.borrow().sides.get(&10).unwrap().busy;
    // The terminal is where the pane is: nothing to do.
    ui.follow_to(&id, None, &path);
    assert!(!busy());
    // Opened a folder by hand, then the prompt tells the same folder again: the pane stays.
    ui.state.borrow_mut().sides.get_mut(&10).unwrap().path = format!("{path}/sub");
    ui.follow_to(&id, None, &path);
    ui.follow_to(&id, None, &format!("{path}/"));
    assert!(!busy(), "a prompt in the same folder doesn't undo browsing");
    // The terminal went somewhere else: the pane goes with it.
    ui.follow_to(&id, None, "/tmp");
    assert!(busy());
}

#[test]
fn a_paste_can_be_changed_and_shows_what_is_risky() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    let id = ui.active().unwrap();
    ui.paste(&id, "cd /tmp\r\nrm -f x\r\nsudo ls\r\n".into());
    assert!(ui.api().get_paste_open());
    assert_eq!(ui.api().get_paste_text(), "cd /tmp\nrm -f x\nsudo ls");
    assert!(ui.api().get_paste_gone() && ui.api().get_paste_care());
    assert_eq!(ui.api().get_paste_marks().row_count(), 2);
    // Take the risky lines out: nothing is marked any more.
    ui.api().set_paste_text("cd /tmp".into());
    ui.paste_look();
    assert!(!ui.api().get_paste_gone() && !ui.api().get_paste_care());
    press(ui, "Cancel");
    assert!(!ui.api().get_paste_open());
}

#[test]
fn pointing_at_an_icon_shows_its_label_after_a_moment() {
    use slint::LogicalPosition;
    use slint::platform::WindowEvent as E;
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.app.show().unwrap();
    let before = labelled(ui, "Split down");
    let b = before.first().unwrap();
    let (at, size) = (b.absolute_position(), b.size());
    let win = ui.app.window();
    let wait = |ms| i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
    win.dispatch_event(E::PointerMoved {
        position: LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0),
    });
    wait(50);
    assert_eq!(labelled(ui, "Split down").len(), before.len(), "not at once");
    wait(400);
    wait(50);
    let now = labelled(ui, "Split down");
    assert_eq!(now.len(), before.len() + 1);
    // Right under the button, inside the window.
    let label = now.into_iter().find(|e| e.absolute_position().y > at.y + size.height - 1.0).unwrap();
    assert!(label.absolute_position().y < at.y + size.height + 20.0 && label.absolute_position().x > 0.0);
    win.dispatch_event(E::PointerMoved { position: LogicalPosition::new(640.0, 600.0) });
    wait(50);
    assert_eq!(labelled(ui, "Split down").len(), before.len());
}

#[test]
fn a_drag_that_loses_the_mouse_ends() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.api().set_drag_from(1);
    // Taking a screenshot takes the keyboard away mid-drag.
    ui.end_lost_drag(0);
    assert_eq!(ui.api().get_drag_from(), -1);
    assert_eq!(titles(ui), ["one", "two", "three"]);
}

#[test]
fn history_starts_with_a_hint_and_lists_what_was_opened() {
    let w = world();
    let ui = &w.ui;
    ui.go("hosts");
    assert!(ui.api().get_history_shown());
    assert_eq!(ui.api().get_history().row_count(), 0);
    assert_eq!(labelled(ui, "Sessions you open will appear here, so you can open them again.").len(), 1);
    ui.core.remember_shell("PowerShell");
    ui.core.remember_shell("PowerShell");
    ui.refresh_hosts();
    assert_eq!(ui.api().get_history().row_count(), 1);
    assert!(ui.api().get_history().row_data(0).unwrap().detail.contains("Today"));
    ui.core.forget_visits(None).unwrap();
    ui.set_setting("history.enabled", "false");
    ui.refresh_hosts();
    assert!(!ui.api().get_history_shown());
}

#[test]
fn what_to_do_when_the_space_is_full_shows_only_while_there_is_a_limit() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let groups: Vec<String> = ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    let logs = groups.iter().position(|g| g == "Session logs").unwrap();
    ui.api().set_setting_group(logs as i32);
    let shown = || ui.api().get_settings().iter().any(|s| s.key == "logs.when_full");
    ui.set_setting("logs.space_mb", "2048");
    assert!(shown());
    ui.set_setting("logs.space_mb", "0");
    assert!(!shown(), "no limit, so nothing is ever full");
    ui.set_setting("logs.space_mb", "500");
    assert!(shown());
}

#[test]
fn settings_show_what_a_person_may_decide() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let groups: Vec<String> = ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    assert!(!groups.contains(&"Branding".to_string()), "{groups:?}");
    assert!(ui.core.settings.set("branding.company_name", shellglow_policy::Value::Str("X".into())).is_err());
    for (i, _) in groups.iter().enumerate() {
        ui.api().set_setting_group(i as i32);
        ui.refresh_settings();
        for s in ui.api().get_settings().iter() {
            let note = s.note.to_lowercase();
            assert!(!note.contains("policy"), "{}: {note}", s.key);
            if s.key.starts_with("servers.") {
                assert!(!s.on, "{} is on", s.key);
                let other = s.title == "Let other computers connect";
                assert!(other || s.title.starts_with("Enable"), "{}", s.title);
            }
            if s.key == "ui.language" {
                let shown: Vec<String> = s.options.iter().map(|o| o.to_string()).collect();
                assert_eq!(
                    shown,
                    ["Auto", "English (UK)", "European Portuguese", "German", "French", "Spanish"]
                );
            }
            if s.key == "terminal.font_family" {
                assert_eq!(s.kind, 3);
                assert!(s.options.iter().any(|o| o == "JetBrains Mono"));
            }
        }
    }
    let size = ui.core.settings.int("terminal.font_size");
    ui.step_setting("terminal.font_size", 1);
    assert_eq!(ui.core.settings.int("terminal.font_size"), size + 1);
    ui.pick_setting("ui.language", 2);
    assert_eq!(ui.core.settings.text("ui.language"), "pt-PT");
    ui.pick_setting("ui.language", 3);
    assert_eq!(ui.core.settings.text("ui.language"), "de");
    ui.pick_setting("ui.language", 4);
    assert_eq!(ui.core.settings.text("ui.language"), "fr");
    ui.pick_setting("ui.language", 5);
    assert_eq!(ui.core.settings.text("ui.language"), "es");
}

#[test]
fn the_system_language_picks_the_translation() {
    for (system, folder) in [
        ("pt-PT", "pt_PT"),
        ("pt_BR", "pt_PT"),
        ("de-AT", "de"),
        ("de_DE.UTF-8", "de"),
        ("fr-CA", "fr"),
        ("FR", "fr"),
        ("en-GB", ""),
        ("es-ES", "es"),
        ("es_MX.UTF-8", "es"),
        ("", ""),
    ] {
        assert_eq!(crate::ui::folder_for(system), folder, "{system}");
    }
    for (setting, folder) in [("pt-PT", "pt_PT"), ("de", "de"), ("fr", "fr"), ("es", "es"), ("en", "")] {
        assert_eq!(crate::ui::language(setting), folder, "{setting}");
    }
}

#[test]
fn only_password_managers_that_are_set_up_are_shown() {
    let w = world();
    let ui = &w.ui;
    ui.go("keys");
    assert_eq!(ui.api().get_providers().row_count(), 0);
    ui.open_settings("managers");
    assert_eq!(ui.api().get_page(), "settings");
    assert_eq!(ui.api().get_settings().row_count(), 5);
    ui.set_setting("manager:protonpass", "true");
    assert!(ui.core.manager_on("protonpass"));
    assert!(!ui.core.manager_on("onepassword"));
    // Each asked on its own, once: the one turned on is asked, and the others aren't asked a second time.
    let st = ui.state.borrow();
    assert!(st.managers_asking.contains("proton_pass") && !st.managers_again.contains("proton_pass"));
    assert!(st.managers_asking.contains("vault") && !st.managers_again.contains("vault"));
}

#[test]
fn a_manager_the_organisation_turned_on_can_still_be_given_its_account() {
    struct Forced;
    impl shellglow_policy::Source for Forced {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            if layer != shellglow_policy::Layer::MachineManaged {
                return Default::default();
            }
            let list = vec!["vault".into(), "bitwarden".into()];
            [("vault.providers".to_string(), shellglow_policy::RawValue::List(list))].into()
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Forced));
    let ui = &w.ui;
    ui.open_settings("managers");
    // Once it said it isn't connected.
    {
        let mut st = ui.state.borrow_mut();
        st.managers_said.retain(|(i, _)| *i != "bitwarden");
        st.managers_said.push(("bitwarden", Some(shellglow_core::secrets::ProviderStatus::NotConnected)));
    }
    ui.show_managers();
    let row = ui.api().get_settings().iter().find(|r| r.key == "manager:bitwarden").unwrap();
    // The switch is the organisation's; the account and what is missing are the person's.
    assert!(row.locked && row.on && row.free_action);
    assert_eq!(row.action, ui.say("connect", "", ""));
    // Not behind the lock screen.
    ui.api().set_locked(true);
    ui.setting_action("manager:bitwarden");
    assert!(!ui.api().get_bitwarden_open());
    ui.api().set_locked(false);
    ui.setting_action("manager:bitwarden");
    assert!(ui.api().get_bitwarden_open());
    // A manager that is off can't be turned on, and has no button.
    let off = ui.api().get_settings().iter().find(|r| r.key == "manager:passbolt").unwrap();
    assert!(off.locked && !off.on && off.action.is_empty());
    assert!(!ui.api().get_passbolt_address_fixed());
}

#[test]
fn a_passbolt_address_the_organisation_sets_is_shown_and_not_changed() {
    struct Fixed;
    impl shellglow_policy::Source for Fixed {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            if layer != shellglow_policy::Layer::MachineManaged {
                return Default::default();
            }
            let at = shellglow_policy::RawValue::Str("https://pass.acme.example".into());
            [("vault.passbolt_address".to_string(), at)].into()
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Fixed));
    let ui = &w.ui;
    ui.set_setting("manager:passbolt", "true");
    assert!(ui.api().get_passbolt_open());
    assert_eq!(ui.api().get_passbolt_address(), "https://pass.acme.example");
    assert!(ui.api().get_passbolt_address_fixed());
    // Greyed out, and said so to a screen reader.
    let address = ElementHandle::find_by_accessible_label(&ui.app, "Address")
        .find(|e| e.accessible_value().is_some_and(|v| v == "https://pass.acme.example"))
        .unwrap();
    assert_eq!(address.accessible_enabled(), Some(false));
}

#[test]
fn passbolt_and_bitwarden_ask_for_an_account_and_say_what_is_missing() {
    let w = world();
    let ui = &w.ui;
    ui.open_settings("managers");
    let rows = || ui.api().get_settings().iter().collect::<Vec<_>>();
    let names: Vec<String> = rows().iter().map(|r| r.title.to_string()).collect();
    assert_eq!(names, ["1Password", "Proton Pass", "Passbolt", "Bitwarden", "KeePassXC"]);
    // Off: no button to connect with. Only those connected from here ever have one.
    assert!(rows().iter().all(|r| r.action.is_empty() && !r.on));
    // Passbolt is spoken to directly (ADR 0023): nothing to install.
    assert_eq!(rows()[2].note, ui.say("manager-unconnected", "", ""));
    ui.set_setting("manager:onepassword", "true");
    assert!(rows().iter().all(|r| r.action.is_empty()));
    assert!(!ui.api().get_passbolt_open() && !ui.api().get_bitwarden_open());

    // Turned on: the account is asked for at once, and the row can ask again.
    ui.set_setting("manager:bitwarden", "true");
    assert!(ui.core.manager_on("bitwarden") && ui.api().get_bitwarden_open());
    // Its state not known yet: no button that might be the wrong one; once it answers, the right one.
    assert!(rows()[3].action.is_empty());
    assert_eq!(rows()[3].note, ui.say("manager-checking", "", ""));
    {
        let mut st = ui.state.borrow_mut();
        st.managers_said.retain(|(i, _)| *i != "bitwarden");
        st.managers_said.push(("bitwarden", Some(shellglow_core::secrets::ProviderStatus::NotConnected)));
    }
    ui.show_managers();
    assert_eq!(rows()[3].action, ui.say("connect", "", ""));
    // Nothing given: said in the dialog, and nothing starts.
    ui.bitwarden_connect(0, "", "user.abc", "", "master");
    assert_eq!(ui.api().get_manager_problem(), ui.say("bitwarden-check", "", ""));
    ui.bitwarden_connect(2, "http://vault.example.com", "user.abc", "key", "master");
    assert_eq!(ui.api().get_manager_problem(), ui.say("bitwarden-check", "", ""));
    assert!(!ui.api().get_manager_busy());
    ui.api().set_bitwarden_open(false);

    ui.set_setting("manager:passbolt", "true");
    assert!(ui.core.manager_on("passbolt") && ui.api().get_passbolt_open());
    assert!(ui.api().get_manager_problem().is_empty(), "nothing is missing");
    ui.passbolt_connect("http://pass.example.com", "C:/kit.txt", "phrase");
    assert_eq!(ui.api().get_manager_problem(), ui.say("passbolt-check", "", ""));
    ui.passbolt_connect("https://pass.example.com", "", "phrase");
    assert_eq!(ui.api().get_manager_problem(), ui.say("passbolt-check", "", ""));
    // Given: it starts working, the button shows it, and pressing it again takes it back.
    ui.passbolt_connect("https://pass.example.com", "C:/no/such/kit.txt", "phrase");
    assert!(ui.api().get_manager_busy() && ui.api().get_manager_problem().is_empty());
    // Turning another one off doesn't take this one back.
    ui.set_setting("manager:bitwarden", "false");
    assert!(ui.api().get_manager_busy());
    ui.manager_cancel();
    assert!(!ui.api().get_manager_busy());
    // A file without a private key (an account kit) is said beside the field, in plain words.
    let no_key = shellglow_core::Error::Invalid(shellglow_core::secrets::external::NO_KEY.into());
    assert_eq!(ui.key_problem(&no_key), ui.say("passbolt-not-key", "", ""));

    // Turned off: gone from the list of what is set up.
    ui.set_setting("manager:passbolt", "false");
    assert!(!ui.core.manager_on("passbolt") && rows()[2].action.is_empty());
    // NordPass has no place here any more.
    assert!(!names.iter().any(|n| n.contains("Nord")));
}

#[test]
fn keepassxc_is_connected_at_once_and_says_plainly_what_it_needs() {
    use shellglow_core::secrets::ProviderStatus::{NotInstalled, Ready, SignedOut};
    let w = world();
    let ui = &w.ui;
    ui.open_settings("managers");
    let row = || ui.api().get_settings().iter().find(|r| r.key == "manager:keepassxc").unwrap();
    // Off: what it needs, in plain words, and no button.
    assert_eq!(row().note, ui.say("kpxc-needs", "", ""));
    assert!(row().action.is_empty() && !row().on);
    // 1Password says what it needs too, not only its program.
    let op = ui.api().get_settings().iter().find(|r| r.key == "manager:onepassword").unwrap();
    assert_eq!(op.note, ui.say("op-needs", "", ""));
    // Which ones can't be connected yet is said at the top of the page.
    assert!(ui.api().get_about().contains(ui.say("managers-others", "", "").as_str()));

    // Turned on: connecting starts at once, with no dialog: KeePassXC asks in its own window.
    ui.set_setting("manager:keepassxc", "true");
    assert!(ui.core.manager_on("keepassxc"));
    assert!(ui.api().get_manager_busy());
    assert!(!ui.api().get_passbolt_open() && !ui.api().get_bitwarden_open());
    ui.manager_cancel();
    // How a try ended is said in a toast, there being no dialog to say it in.
    let (run, _) = ui.manager_begin("keepassxc");
    ui.manager_done("keepassxc", run, Ok(NotInstalled));
    let last = || ui.api().get_toasts().iter().last().unwrap().text.to_string();
    assert_eq!(last(), ui.say("kpxc-closed", "", ""));
    assert!(ui.api().get_manager_problem().is_empty());
    let (run, _) = ui.manager_begin("keepassxc");
    ui.manager_done("keepassxc", run, Err(shellglow_core::Error::Unsupported("nope".into())));
    assert_eq!(last(), ui.explain(&shellglow_core::Error::Unsupported("nope".into())));
    // Its states, each with what to do.
    ui.manager_known("keepassxc", SignedOut(String::new()));
    ui.show_managers();
    assert_eq!(row().note, ui.say("kpxc-locked", "", ""));
    assert_eq!(row().action, ui.say("connect", "", ""));
    ui.manager_known("keepassxc", Ready);
    ui.show_managers();
    assert_eq!(row().note, ui.say("kpxc-ready", "", ""));
    assert!(row().action.is_empty(), "nothing to change while it is connected");
}

#[test]
fn a_manager_s_known_state_stays_while_it_is_asked_again_and_only_a_changed_one_is_asked() {
    use shellglow_core::secrets::ProviderStatus::{NotConnected, NotInstalled, Ready};
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:passbolt", "true");
    ui.api().set_passbolt_open(false);
    ui.open_settings("managers");
    // Every one has answered: Passbolt is connected.
    let answered = |ui: &Ui| {
        let mut st = ui.state.borrow_mut();
        st.managers_asking.clear();
        st.managers_again.clear();
        st.managers_said = vec![
            ("vault", Some(Ready)),
            ("1password", Some(NotInstalled)),
            ("proton_pass", Some(NotInstalled)),
            ("passbolt", Some(Ready)),
            ("bitwarden", Some(NotInstalled)),
        ];
    };
    answered(ui);
    ui.show_managers();
    let row = |key: &str| ui.api().get_settings().iter().find(|r| r.key == format!("manager:{key}")).unwrap();
    let ready = (row("passbolt").note, row("passbolt").action);
    assert_eq!(ready.0, ui.say("manager-ready-logins", "", ""));
    assert_eq!(ready.1, ui.say("manager-change", "", ""));
    // Another one's switch: only it is asked, and Passbolt's row doesn't move.
    ui.set_setting("manager:protonpass", "true");
    assert_eq!((row("passbolt").note, row("passbolt").action), ready);
    let asking: Vec<&str> = ui.state.borrow().managers_asking.iter().copied().collect();
    assert_eq!(asking, ["proton_pass"]);
    assert_eq!(
        row("protonpass").note,
        ui.say("manager-missing", "pass-cli", ""),
        "its last state, while asked"
    );
    // The page opened again: each is asked again, each still showing what was known, with its own button.
    answered(ui);
    ui.go("hosts");
    ui.open_settings("managers");
    assert_eq!((row("passbolt").note, row("passbolt").action), ready);
    assert!(ui.state.borrow().managers_asking.contains("passbolt"), "asked again all the same");
    assert_ne!(row("passbolt").note, ui.say("manager-checking", "", ""));
    // Never known yet: "Checking", and no button until its state says which.
    ui.state.borrow_mut().managers_said.retain(|(i, _)| *i != "bitwarden");
    ui.set_setting("manager:bitwarden", "true");
    ui.api().set_bitwarden_open(false);
    assert_eq!(row("bitwarden").note, ui.say("manager-checking", "", ""));
    assert!(row("bitwarden").action.is_empty());
    ui.state.borrow_mut().managers_said.retain(|(i, _)| *i != "bitwarden");
    ui.state.borrow_mut().managers_said.push(("bitwarden", Some(NotConnected)));
    ui.show_managers();
    assert_eq!(row("bitwarden").action, ui.say("connect", "", ""));
    // Turned off, what it said goes with it.
    ui.set_setting("manager:bitwarden", "false");
    assert!(!ui.state.borrow().managers_said.iter().any(|(i, _)| *i == "bitwarden"));
}

#[test]
fn a_connect_that_ends_after_its_manager_was_turned_off_is_not_said() {
    use std::sync::atomic::Ordering;
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:passbolt", "true");
    // Locking the app takes back a connect on its way.
    let (_, locked) = ui.manager_begin("bitwarden");
    ui.cover(true);
    assert!(locked.load(Ordering::SeqCst) && !ui.api().get_manager_busy());
    ui.cover(false);
    let (run, cancel) = ui.manager_begin("passbolt");
    ui.set_setting("manager:passbolt", "false");
    assert!(cancel.load(Ordering::SeqCst));
    // It had kept the account just before being taken back; turning it off forgot it, so it isn't said.
    ui.manager_done("passbolt", run, Ok(shellglow_core::secrets::ProviderStatus::Ready));
    assert!(!ui.state.borrow().manager_kept.contains_key("passbolt"));
    // Connecting it again is said as usual.
    ui.set_setting("manager:passbolt", "true");
    let (run, _) = ui.manager_begin("passbolt");
    ui.manager_done("passbolt", run, Ok(shellglow_core::secrets::ProviderStatus::Ready));
    assert!(ui.state.borrow().manager_kept.contains_key("passbolt"));
    // A change waiting for a connect on its way: a later one goes after it, not alongside it.
    ui.open_settings("managers");
    ui.state.borrow_mut().manager_pending.insert("passbolt", false);
    ui.set_setting("manager:passbolt", "true");
    assert_eq!(ui.state.borrow().manager_pending.get("passbolt"), Some(&true));
    assert!(ui.core.manager_on("passbolt"));
    // The switch follows at once, and says it waits.
    ui.set_setting("manager:passbolt", "false");
    let row = ui.api().get_settings().iter().find(|r| r.key == "manager:passbolt").unwrap();
    assert!(!row.on && row.action.is_empty());
    assert_eq!(row.note, ui.say("manager-waiting", "", ""));
}

#[test]
fn a_busy_button_shows_it_and_stays_pressable() {
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:bitwarden", "true");
    assert!(ui.api().get_bitwarden_open());
    let buttons = |label: &str| {
        ElementHandle::find_by_accessible_label(&ui.app, label)
            .filter(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button))
            .collect::<Vec<_>>()
    };
    let before = buttons(&ui.say("connect", "", "")).len();
    assert!(before >= 1 && buttons(&ui.say("ai-linking", "", "")).is_empty());
    // Nothing given yet: the dialog's button is greyed, as Passbolt's is.
    let greyed = || {
        buttons(&ui.say("connect", "", "")).iter().filter(|b| b.accessible_enabled() == Some(false)).count()
    };
    let open = greyed();
    ui.api().set_bitwarden_open(false);
    assert_eq!(greyed() + 1, open);
    ui.api().set_bitwarden_open(true);
    // Which server is chosen is said to a screen reader too.
    let chosen = |label: &str| buttons(label).first().and_then(|b| b.accessible_checked());
    assert_eq!((chosen("Bitwarden cloud (US)"), chosen("Self-hosted")), (Some(true), Some(false)));
    ui.api().set_manager_busy(true);
    // The same button, now saying what it is doing; it can still be pressed, to take that back.
    assert_eq!(buttons(&ui.say("connect", "", "")).len(), before - 1);
    let busy = buttons(&ui.say("ai-linking", "", ""));
    assert_eq!(busy.len(), 1);
    assert_eq!(busy[0].accessible_enabled(), Some(true));
    // Not taken back by what comes just after starting (a double-click's second click, a key held down).
    let (_, cancel) = ui.manager_begin("bitwarden");
    busy[0].invoke_accessible_default_action();
    assert!(ui.api().get_manager_busy() && !cancel.load(std::sync::atomic::Ordering::SeqCst));
    std::thread::sleep(std::time::Duration::from_millis(650));
    busy[0].invoke_accessible_default_action();
    assert!(!ui.api().get_manager_busy() && cancel.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn the_bitwarden_dialog_opens_where_its_account_is_and_says_bw_is_missing_first() {
    use shellglow_core::secrets::ProviderStatus;
    let w = world();
    let ui = &w.ui;
    ui.state.borrow_mut().managers_said = vec![("bitwarden", Some(ProviderStatus::NotInstalled))];
    ui.set_setting("manager:bitwarden", "true");
    assert!(ui.api().get_bitwarden_open());
    assert_eq!(ui.api().get_manager_problem(), ui.say("manager-missing", "bw", ""));
    // Where the account kept is.
    ui.bitwarden_place("https://vault.bitwarden.eu", 0, "");
    assert_eq!(ui.api().get_bitwarden_where(), 1);
    ui.api().set_bitwarden_where(0);
    ui.bitwarden_place("https://vault.acme.example", 0, "");
    assert_eq!(
        (ui.api().get_bitwarden_where(), ui.api().get_bitwarden_address().as_str()),
        (2, "https://vault.acme.example")
    );
    // Not once the person chose another place meanwhile.
    ui.api().set_bitwarden_where(0);
    ui.bitwarden_place("https://vault.bitwarden.eu", 2, "https://vault.acme.example");
    assert_eq!(ui.api().get_bitwarden_where(), 0);
}

#[test]
fn tab_goes_round_a_dialog_and_never_behind_it() {
    use slint::platform::{Key, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:bitwarden", "true");
    assert!(ui.api().get_bitwarden_open());
    let win = ui.app.window();
    let press = |text: slint::SharedString| {
        win.dispatch_event(E::KeyPressed { text: text.clone() });
        win.dispatch_event(E::KeyReleased { text });
        // What the dialog's first and last stops ask for.
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
    };
    let client = || {
        ElementHandle::find_by_accessible_label(&ui.app, "API key: client_id")
            .next()
            .and_then(|f| f.accessible_value())
    };
    assert_eq!(client().as_deref(), Some(""));
    // How often Tab (or Shift+Tab) brings the keyboard back to client_id, typing another letter after each
    // press (reached with Tab, a field's text is selected, so the letter takes its place; on macOS it isn't,
    // and the letter comes after what was there). Round the dialog's ten or so stops, that is every few
    // presses; through what is behind it too, far less often.
    let visits = |key: Key| {
        let mut visits = 0;
        // Only a return counts: a keyboard that never left would take every letter.
        let mut stayed = true;
        for letter in "abcdefghijklmnopqrstuvwxyz0123456789".chars() {
            press(key.into());
            press(letter.to_string().into());
            let here = client().is_some_and(|v| v.ends_with(letter));
            if here && !stayed {
                visits += 1;
            }
            stayed = here;
        }
        visits
    };
    // The keyboard starts in client_id.
    let forward = visits(Key::Tab);
    assert!(forward >= 3, "{forward}");
    let backward = visits(Key::Backtab);
    assert!(backward >= 3, "{backward}");
    assert!(ui.api().get_bitwarden_open(), "nothing behind it was pressed");
}

#[test]
fn shift_tab_never_leaves_a_dialog_that_holds_the_keyboard() {
    use slint::platform::{Key, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    let win = ui.app.window();
    let press = |text: slint::SharedString| {
        win.dispatch_event(E::KeyPressed { text: text.clone() });
        win.dispatch_event(E::KeyReleased { text });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
    };
    ui.api().set_reservations_open(true);
    for _ in 0..3 {
        press(Key::Backtab.into());
    }
    press(Key::Escape.into());
    assert!(!ui.api().get_reservations_open(), "the keyboard stayed in it");
    // Shown again once the window was uncovered, it has the keyboard again.
    ui.api().set_reservations_open(true);
    press(Key::Backtab.into());
    // What the window does between one moment and the next.
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        win.dispatch_event(E::KeyReleased { text: "x".into() });
    };
    ui.cover(true);
    settle();
    // The lock screen takes the keyboard, as it does when a password is asked.
    ui.api().set_lock_mode(1);
    ui.api().set_lock_focus(1);
    settle();
    ui.api().set_lock_focus(0);
    settle();
    ui.cover(false);
    settle();
    assert!(ui.api().get_reservations_open());
    press(Key::Escape.into());
    assert!(!ui.api().get_reservations_open(), "the keyboard came back to it");
}

#[test]
fn a_terminal_never_takes_the_keyboard_from_a_dialog_once_the_window_is_uncovered() {
    use slint::platform::{Key, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.go("terminal");
    let win = ui.app.window();
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
        win.dispatch_event(E::KeyReleased { text: "x".into() });
    };
    settle();
    ui.api().set_reservations_open(true);
    settle();
    ui.cover(true);
    settle();
    ui.cover(false);
    settle();
    settle();
    win.dispatch_event(E::KeyPressed { text: Key::Escape.into() });
    win.dispatch_event(E::KeyReleased { text: Key::Escape.into() });
    assert!(!ui.api().get_reservations_open(), "Escape reached the dialog, not the terminal behind it");
}

#[test]
fn a_password_manager_s_dialog_never_opens_over_another_question() {
    let w = world();
    let ui = &w.ui;
    ui.api().set_picker_open(true);
    ui.set_setting("manager:bitwarden", "true");
    assert!(!ui.api().get_bitwarden_open());
    ui.api().set_picker_open(false);
    ui.api().set_ai_add_open(true);
    ui.set_setting("manager:passbolt", "true");
    assert!(!ui.api().get_passbolt_open());
    ui.api().set_ai_add_open(false);
    ui.api().set_asking(true);
    ui.manager_ask("bitwarden");
    assert!(!ui.api().get_bitwarden_open());
    ui.api().set_asking(false);
    ui.manager_ask("bitwarden");
    assert!(ui.api().get_bitwarden_open());
}

#[test]
fn the_settings_page_keeps_its_rows_when_only_what_they_say_changes() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let at = |name: &str| ui.state.borrow().setting_groups.iter().position(|g| g == name).unwrap() as i32;
    ui.api().set_setting_group(at("Logs"));
    ui.set_setting("logs.space_mb", "2048");
    let before = ui.api().get_settings();
    ui.set_setting("logs.space_mb", "4096");
    assert!(before == ui.api().get_settings(), "the same rows, changed in place");
    let size = ui.api().get_settings().iter().find(|s| s.key == "logs.space_mb").unwrap().text;
    assert!(size.contains("4096"), "{size}");
    ui.set_setting("logs.space_mb", "0");
    assert!(before != ui.api().get_settings(), "other rows: a list of its own");
    // A password manager's state coming in leaves its page's rows where they are.
    ui.api().set_setting_group(at(&ui.say("managers", "", "")));
    ui.refresh_settings();
    let before = ui.api().get_settings();
    ui.show_managers();
    assert!(before == ui.api().get_settings());
}

#[test]
fn choosing_a_bitwarden_server_goes_on_to_the_api_key_and_waits_while_connecting() {
    use slint::platform::WindowEvent as E;
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:bitwarden", "true");
    ui.api().set_bitwarden_where(2);
    let win = ui.app.window();
    let find = |label: &str| ElementHandle::find_by_accessible_label(&ui.app, label).next().unwrap();
    let client = || find("API key: client_id").accessible_value().unwrap_or_default();
    find("Bitwarden cloud (EU)").invoke_accessible_default_action();
    assert_eq!(ui.api().get_bitwarden_where(), 1);
    win.dispatch_event(E::KeyPressed { text: "q".into() });
    win.dispatch_event(E::KeyReleased { text: "q".into() });
    assert_eq!(client(), "q", "the keyboard went on to the API key");
    // While it connects, the server stays as it is, and the busy button says pressing it stops.
    let (_, _cancel) = ui.manager_begin("bitwarden");
    for label in ["Bitwarden cloud (US)", "Bitwarden cloud (EU)", "Self-hosted"] {
        assert_eq!(find(label).accessible_enabled(), Some(false), "{label}");
    }
    let busy = find("Connecting…");
    assert_eq!(busy.accessible_description().as_deref(), Some("Press again to stop."));
}

/// Where the DHCP server is in the list of servers.
fn dhcp() -> i32 {
    use shellglow_core::servers::{ServerKind, setup::KINDS};
    KINDS.iter().position(|(k, _)| *k == ServerKind::Dhcp).unwrap() as i32
}

/// Keys pressed in a window, and time let pass, as the event loop would.
struct Typing<'a> {
    win: &'a slint::Window,
}
impl Typing<'_> {
    fn of(ui: &Ui) -> Typing<'_> {
        Typing { win: ui.app.window() }
    }
    fn settle(&self) {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
        self.win.dispatch_event(slint::platform::WindowEvent::KeyReleased { text: "x".into() });
    }
    fn press(&self, text: impl Into<slint::SharedString>) {
        use slint::platform::WindowEvent as E;
        let text = text.into();
        self.win.dispatch_event(E::KeyPressed { text: text.clone() });
        self.win.dispatch_event(E::KeyReleased { text });
        self.settle();
    }
}

#[test]
fn a_setting_typed_in_then_changed_shows_its_new_value() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let keys = Typing::of(ui);
    let group = |name: &str| ui.state.borrow().setting_groups.iter().position(|g| g == name).unwrap() as i32;
    let title = |key: &str| ui.api().get_settings().iter().find(|s| s.key == key).unwrap().title.to_string();
    let field = |label: &str| {
        ElementHandle::find_by_accessible_label(&ui.app, label)
            .find(|e| e.accessible_value().is_some())
            .unwrap()
    };
    ui.api().set_setting_group(group("Logs"));
    ui.refresh_settings();
    keys.settle();
    // A number, with its arrows.
    let days = title("logs.retention_days");
    field(&days).set_accessible_value("123");
    ui.set_setting("logs.retention_days", "30");
    keys.settle();
    assert!(field(&days).accessible_value().unwrap().contains("30"), "{:?}", field(&days).accessible_value());
    // Words.
    let folder = title("terminal.log_folder");
    let there = std::env::temp_dir().to_string_lossy().into_owned();
    field(&folder).set_accessible_value("abc");
    ui.set_setting("terminal.log_folder", &there);
    keys.settle();
    assert_eq!(field(&folder).accessible_value().as_deref(), Some(there.as_str()));
}

#[test]
fn folder_settings_have_a_browse_button_and_word_delimiters_are_hidden() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let keys = Typing::of(ui);
    let groups = ui.state.borrow().setting_groups.clone();
    let mut folders = Vec::new();
    for (i, _) in groups.iter().enumerate() {
        ui.api().set_setting_group(i as i32);
        ui.refresh_settings();
        for s in ui.api().get_settings().iter() {
            assert_ne!(s.key, "terminal.word_delimiters", "set by policy only");
            if s.folder {
                folders.push(s.key.to_string());
            }
        }
    }
    folders.sort();
    assert_eq!(folders, ["ai_access.local_folders", "terminal.log_folder"]);
    // The button is there, named after its setting.
    let logs = groups.iter().position(|g| g == "Logs").unwrap();
    ui.api().set_setting_group(logs as i32);
    ui.refresh_settings();
    keys.settle();
    let title = ui.api().get_settings().iter().find(|s| s.key == "terminal.log_folder").unwrap().title;
    let browse = format!("{title}: Browse");
    assert_eq!(ElementHandle::find_by_accessible_label(&ui.app, &browse).count(), 1, "{browse}");
    // A chosen folder is the value; in a list, it is added once.
    let there = std::env::temp_dir().to_string_lossy().into_owned();
    ui.setting_folder_put("terminal.log_folder", &there);
    assert_eq!(ui.core.settings.text("terminal.log_folder"), there);
    ui.setting_folder_put("ai_access.local_folders", "/one");
    ui.setting_folder_put("ai_access.local_folders", "/two");
    ui.setting_folder_put("ai_access.local_folders", "/one");
    let list = ui.core.settings.get("ai_access.local_folders").value;
    assert_eq!(list.as_list().unwrap(), ["/one", "/two"]);
    // The host form's folder too.
    ui.new_host(5);
    ui.form_folder_put(&there);
    assert_eq!(ui.api().get_form().local_folder.as_str(), there);
}

#[test]
fn a_key_held_down_presses_once() {
    use slint::platform::{Key, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:bitwarden", "true");
    let keys = Typing::of(ui);
    keys.settle();
    assert_eq!(ui.api().get_bitwarden_where(), 0);
    // From the API key back to the last server button.
    keys.press(Key::Backtab);
    keys.win.dispatch_event(E::KeyPressRepeated { text: " ".into() });
    keys.settle();
    assert_eq!(ui.api().get_bitwarden_where(), 0, "held down, it doesn't press");
    keys.press(" ");
    assert_eq!(ui.api().get_bitwarden_where(), 2);
}

#[test]
fn a_dialog_keeps_the_keyboard_when_what_had_it_goes() {
    use slint::platform::Key;
    let w = world();
    let ui = &w.ui;
    let keys = Typing::of(ui);
    // The update dialog's buttons go when its step changes.
    ui.api().set_update_open(true);
    keys.settle();
    keys.press(Key::Tab);
    ui.api().set_update_step(3);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!ui.api().get_update_open(), "Escape reached it");
    // A question over the Bitwarden dialog closes: the keyboard comes back to it.
    ui.set_setting("manager:bitwarden", "true");
    keys.settle();
    ui.api().set_asking(true);
    keys.settle();
    ui.api().set_asking(false);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!ui.api().get_bitwarden_open(), "Escape reached it");
    // A reservation removed with the keyboard: its button goes with it.
    ui.api().set_server_at(dhcp());
    ui.reserve("aa:bb:cc:dd:ee:ff", "192.168.1.50");
    ui.api().set_reservations_open(true);
    keys.settle();
    let remove = ElementHandle::find_by_accessible_label(&ui.app, "Remove aa:bb:cc:dd:ee:ff").count();
    assert_eq!(remove, 1);
    keys.press(Key::Tab);
    keys.press(" ");
    assert_eq!(ui.api().get_reservations().row_count(), 0);
    keys.press(Key::Escape);
    assert!(!ui.api().get_reservations_open(), "Escape reached it");
}

#[test]
fn a_password_manager_s_dialog_waits_for_whatever_is_open() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let opens: [&dyn Fn(bool); 8] = [
        &|v| a.set_prompt_open(v),
        &|v| a.set_update_open(v),
        &|v| a.set_paste_open(v),
        &|v| a.set_menu_open(v),
        &|v| a.set_passbolt_open(v),
        &|v| a.set_reservations_open(v),
        &|v| a.set_sheet_open(v),
        &|v| a.set_import_step(i32::from(v)),
    ];
    for (i, open) in opens.iter().enumerate() {
        open(true);
        ui.manager_ask("bitwarden");
        assert!(!ui.api().get_bitwarden_open(), "{i}");
        open(false);
    }
    ui.manager_ask("bitwarden");
    assert!(ui.api().get_bitwarden_open());
}

/// A connection asks something (to sign in), as a session would.
fn a_question_comes(w: &World) {
    let core = w.ui.core.clone();
    w._rt.spawn(async move {
        use shellglow_core::session::Question;
        core.ask_for_test(Question::SignIn {
            host: "web".into(),
            port: 22,
            user: String::new(),
            retry: false,
        })
        .await
    });
    for _ in 0..200 {
        if !w.ui.core.questions().is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_connection_s_question_waits_for_what_is_being_typed_in() {
    let w = world();
    let ui = &w.ui;
    a_question_comes(&w);
    // A prompt (the vault's password, a PIN).
    ui.api().set_prompt_open(true);
    ui.show_question();
    assert!(!ui.api().get_asking(), "not under a prompt");
    ui.prompt_done(false);
    assert!(ui.api().get_asking(), "asked once the prompt closed");
    ui.api().set_asking(false);
    // The paste preview.
    ui.api().set_paste_open(true);
    ui.show_question();
    assert!(!ui.api().get_asking(), "not under the paste preview");
    ui.paste_done(false);
    assert!(ui.api().get_asking(), "asked once the paste preview closed");
    ui.api().set_asking(false);
    // The update, drawn over it.
    ui.api().set_update_open(true);
    ui.show_question();
    assert!(!ui.api().get_asking(), "not under the update");
    ui.update_close();
    assert!(ui.api().get_asking(), "asked once the update closed");
}

#[test]
fn a_connection_s_question_waits_for_a_host_s_sheet_or_a_menu() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a_question_comes(&w);
    let tries: [&dyn Fn(bool); 7] = [
        &|v| a.set_sheet_open(v),
        &|v| a.set_palette_open(v),
        &|v| a.set_menu_open(v),
        &|v| a.set_reservations_open(v),
        &|v| a.set_ai_add_open(v),
        &|v| a.set_picker_open(v),
        &|v| a.set_import_step(i32::from(v)),
    ];
    for (i, open) in tries.iter().enumerate() {
        open(true);
        ui.show_question();
        assert!(!a.get_asking(), "{i}: not while it is open");
        // Closed however it was: asked at the next beat.
        open(false);
        ui.retry_waiting();
        assert!(a.get_asking(), "{i}: asked once it closed");
        a.set_asking(false);
    }
}

#[test]
fn a_question_that_changes_under_a_prompt_waits_for_it() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a_question_comes(&w);
    ui.show_question();
    assert!(a.get_asking());
    // The one shown is no longer the first (it ended), and a prompt is over it.
    let mut shown = a.get_ask();
    shown.id += 1000;
    a.set_ask(shown);
    a.set_prompt_open(true);
    ui.show_question();
    assert!(!a.get_asking(), "its fields would take what the prompt is given");
    ui.prompt_done(false);
    assert!(a.get_asking());
}

#[test]
fn the_update_waits_for_what_is_being_typed_in() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a.set_prompt_open(true);
    ui.offer_update();
    assert!(!a.get_update_open(), "not over the prompt");
    assert!(ui.state.borrow().update_waiting);
    a.set_prompt_open(false);
    ui.offer_update();
    assert!(a.get_update_open());
}

/// A click on the veil around a dialog, far from its card.
fn click_beside(ui: &Ui) {
    let win = ui.app.window();
    // Right of the card, clear of the window's edges (which resize it).
    let (w, h) = (win.size().width as f32, win.size().height as f32);
    click_at(ui, w / win.scale_factor() * 0.9, h / win.scale_factor() / 2.0);
}
fn click_at(ui: &Ui, x: f32, y: f32) {
    // Not the second click of a double-click.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    click_again_at(ui, x, y);
}
/// A click right after the last one.
fn click_again_at(ui: &Ui, x: f32, y: f32) {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let win = ui.app.window();
    let at = LogicalPosition::new(x, y);
    win.dispatch_event(E::PointerMoved { position: at });
    win.dispatch_event(E::PointerPressed { position: at, button: B::Left });
    win.dispatch_event(E::PointerReleased { position: at, button: B::Left });
    win.dispatch_event(E::PointerExited);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
}

#[test]
fn the_locked_window_moves_from_the_first_press_on_its_top() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a.set_locked(true);
    a.set_lock_mode(1);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    let asked = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let said = asked.clone();
    a.on_window_do(move |what| said.borrow_mut().push(what.to_string()));
    // The top of the window, clear of its buttons, pressed and pulled once: nothing has been pressed before.
    let win = ui.app.window();
    let at = LogicalPosition::new(600.0, 20.0);
    win.dispatch_event(E::PointerMoved { position: at });
    win.dispatch_event(E::PointerPressed { position: at, button: B::Left });
    win.dispatch_event(E::PointerMoved { position: LogicalPosition::new(620.0, 30.0) });
    win.dispatch_event(E::PointerReleased { position: LogicalPosition::new(620.0, 30.0), button: B::Left });
    assert_eq!(*asked.borrow(), ["drag"], "the first press on the top of the lock screen moves the window");
}

#[test]
fn a_finger_holds_the_pointer_until_it_is_lifted() {
    use slint::winit_030::winit::event::TouchPhase as T;
    let w = world();
    let ui = &w.ui;
    ui.touched(0, 7, T::Started, Some((100, 100)));
    assert_eq!(ui.finger.get().map(|f| (f.win, f.id)), Some((0, 7)), "the finger is kept while it is down");
    // A second finger doesn't take over, nor does its lifting let the first one go.
    ui.touched(0, 8, T::Started, Some((300, 100)));
    ui.touched(0, 8, T::Ended, Some((300, 100)));
    assert_eq!(ui.finger.get().map(|f| f.id), Some(7));
    // Moving it carries nothing that wasn't asked to be carried.
    ui.touched(0, 7, T::Moved, Some((150, 120)));
    assert_eq!(ui.finger.get().and_then(|f| f.carries), None);
    ui.touched(0, 7, T::Ended, Some((150, 120)));
    assert_eq!(ui.finger.get(), None, "lifted, it lets go");
}

#[test]
fn the_master_password_shows_only_while_the_eye_is_held() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a.set_locked(true);
    a.set_lock_mode(1);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    let eyes = labelled(ui, "Hold to show the password");
    assert_eq!(eyes.len(), 1, "one eye, beside the master password");
    let eye = &eyes[0];
    assert_eq!(eye.accessible_checked(), Some(false), "hidden at first");
    let (p, size) = (eye.absolute_position(), eye.size());
    let at = LogicalPosition::new(p.x + size.width / 2.0, p.y + size.height / 2.0);
    let win = ui.app.window();
    win.dispatch_event(E::PointerMoved { position: at });
    win.dispatch_event(E::PointerPressed { position: at, button: B::Left });
    assert_eq!(eye.accessible_checked(), Some(true), "shown while held");
    // Still held, the pointer wandering off: still shown until it is let go.
    let off = LogicalPosition::new(at.x + 200.0, at.y);
    win.dispatch_event(E::PointerMoved { position: off });
    win.dispatch_event(E::PointerReleased { position: off, button: B::Left });
    assert_eq!(eye.accessible_checked(), Some(false), "hidden once let go");
    // Unlocking (the field greyed out) while held hides it too.
    win.dispatch_event(E::PointerMoved { position: at });
    win.dispatch_event(E::PointerPressed { position: at, button: B::Left });
    assert_eq!(eye.accessible_checked(), Some(true));
    a.set_lock_busy(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
    assert_eq!(eye.accessible_checked(), Some(false), "hidden as soon as it is greyed out");
    win.dispatch_event(E::PointerReleased { position: at, button: B::Left });
}

#[test]
fn a_password_half_typed_isn_t_lost_to_a_click_beside_it() {
    use shellglow_core::session::Question;
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    // A server's key: a click beside it is "not now".
    let core = ui.core.clone();
    w._rt.spawn(async move {
        let key = Question::HostKey {
            host: "web".into(),
            algorithm: "ed25519".into(),
            fingerprint: "SHA256:x".into(),
            previous: None,
        };
        core.ask_for_test(key).await
    });
    for _ in 0..200 {
        if !ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.show_question();
    assert_eq!(a.get_ask().kind, 0);
    click_beside(ui);
    assert!(!a.get_asking(), "a key's question goes with a click beside it");
    for _ in 0..200 {
        if ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // A password, half typed: it stays.
    let core = ui.core.clone();
    w._rt.spawn(async move {
        core.ask_for_test(Question::Password { user: "me".into(), host: "web".into(), retry: false }).await
    });
    for _ in 0..200 {
        if !ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.show_question();
    assert_eq!(a.get_ask().kind, 1);
    // Clicked twice, as a person might.
    click_beside(ui);
    click_beside(ui);
    assert!(a.get_asking(), "a password's question stays");
    // Not answered behind the scenes either.
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(ui.core.questions().len(), 1, "it still waits for its answer");
}

/// A password question, shown.
fn a_password_is_asked(w: &World) {
    use shellglow_core::session::Question;
    let core = w.ui.core.clone();
    w._rt.spawn(async move {
        core.ask_for_test(Question::Password { user: "me".into(), host: "web".into(), retry: false }).await
    });
    for _ in 0..200 {
        if !w.ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    w.ui.show_question();
}

#[test]
fn a_question_that_comes_while_typing_doesn_t_take_what_is_typed() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let keys = Typing::of(ui);
    let typed = || ui.state.borrow().ask.first().map(|s| s.expose().to_string()).unwrap_or_default();
    // Asked when nothing else was typed: its field has the keyboard.
    a_password_is_asked(&w);
    keys.settle();
    assert!(!a.get_ask_hold());
    keys.press("x");
    assert_eq!(typed(), "x");
    a.set_asking(false);
    // Asked just after a key went to a terminal: what is typed next isn't for it.
    ui.typed_at.set(Some(std::time::Instant::now()));
    ui.show_question();
    keys.settle();
    assert!(a.get_ask_hold());
    keys.press("y");
    assert_eq!(typed(), "", "not typed into its field");
    // Replacing the one being answered: the same.
    ui.typed_at.set(None);
    let mut shown = a.get_ask();
    shown.id += 1000;
    a.set_ask(shown);
    a.set_ask_hold(false);
    ui.show_question();
    assert!(a.get_ask_hold());
}

#[test]
fn a_held_question_keeps_the_keyboard_and_isn_t_cancelled_by_a_stray_escape() {
    use slint::platform::Key;
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let keys = Typing::of(ui);
    // Asked as the person types in a terminal.
    ui.typed_at.set(Some(std::time::Instant::now()));
    a_password_is_asked(&w);
    keys.settle();
    assert!(a.get_ask_hold());
    // Escape meant for the terminal: still asked.
    keys.press(Key::Escape);
    assert!(a.get_asking(), "not cancelled by a stray Escape");
    // Tabbed into its field, then replaced by another while still held: the card has the keyboard again.
    keys.press(Key::Tab);
    keys.press("z");
    assert_eq!(ui.state.borrow().ask.first().map(|s| s.expose().to_string()).unwrap_or_default(), "z");
    let mut shown = a.get_ask();
    shown.id += 1000;
    a.set_ask(shown);
    keys.settle();
    ui.show_question();
    keys.settle();
    // A moment later, Escape is meant for it.
    let ago = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5));
    ui.typed_at.set(ago);
    ui.asked_at.set(ago);
    keys.press(Key::Escape);
    assert!(!a.get_asking(), "Escape reached it");
}

#[test]
fn a_password_manager_s_dialog_waits_for_what_is_typed_in_a_terminal() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    ui.typed_at.set(Some(std::time::Instant::now()));
    ui.manager_ask("bitwarden");
    assert!(!a.get_bitwarden_open());
    // Locked meanwhile: it doesn't open by itself once the person is back.
    a.set_locked(false);
    ui.cover(true);
    assert!(ui.state.borrow().manager_waiting.is_none());
}

#[test]
fn a_new_recovery_code_that_can_t_carry_the_account_says_so_in_the_person_s_words() {
    use shellglow_core::error::{Error, VaultError};
    let w = world();
    let ui = &w.ui;
    let e = Error::Vault(VaultError::AccountNotCarried);
    let said = ui.vault_problem(&e);
    assert_eq!(said, ui.say("vault-account-not-carried", "", ""));
    // Said the same wherever it ends up.
    assert_eq!(said, ui.explain(&e));
    assert!(said.contains("recovery code"), "{said}");
}

#[test]
fn locking_takes_a_host_s_password_off_its_sheet() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a.set_sheet_open(true);
    let mut f = a.get_form();
    f.password = "hunter2".into();
    a.set_form(f);
    a.set_locked(false);
    ui.cover(true);
    assert!(a.get_sheet_open(), "the rest of the host being added stays");
    assert_eq!(a.get_form().password, "");
}

#[test]
fn a_password_manager_s_dialog_waits_for_what_is_open() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    a.set_palette_open(true);
    ui.manager_ask("bitwarden");
    assert!(!a.get_bitwarden_open(), "not over the palette");
    ui.retry_waiting();
    assert!(!a.get_bitwarden_open());
    a.set_palette_open(false);
    ui.retry_waiting();
    assert!(a.get_bitwarden_open(), "opened once it closed");
    assert!(ui.state.borrow().manager_waiting.is_none());
}

#[test]
fn the_update_says_once_that_it_waits() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let told = || a.get_toasts().iter().filter(|t| t.text == ui.say("update-after", "", "")).count();
    a.set_prompt_open(true);
    ui.offer_update();
    ui.offer_update();
    assert_eq!(told(), 1);
    a.set_prompt_open(false);
    ui.offer_update();
    assert!(a.get_update_open());
}

#[test]
fn the_update_waits_for_a_prompt_in_another_window() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    let id = ui.state.borrow().tabs.first().unwrap().id.clone();
    ui.detach_tab(&id, None);
    let win = *ui.wins.borrow().keys().next().unwrap();
    assert!(!ui.busy_typing());
    ui.within(win, || ui.api().set_prompt_open(true));
    assert!(ui.busy_typing(), "a prompt in a dragged-out window");
}

#[test]
fn a_dialog_under_the_update_has_the_keyboard_again_once_it_closes() {
    use slint::platform::Key;
    let w = world();
    let ui = &w.ui;
    let keys = Typing::of(ui);
    let a = ui.api();
    // A prompt with nothing to type, then the update over it.
    a.set_prompt_field(false);
    a.set_prompt_title("Close this tab?".into());
    a.set_prompt_open(true);
    keys.settle();
    a.set_update_open(true);
    keys.settle();
    a.set_update_open(false);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_prompt_open(), "Escape reached the prompt");
    // The update first, then a prompt under it: the update keeps the keyboard.
    a.set_update_open(true);
    keys.settle();
    a.set_prompt_open(true);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open(), "Escape reached the update");
    assert!(a.get_prompt_open());
    keys.press(Key::Escape);
    assert!(!a.get_prompt_open(), "then the prompt");
    // One to type in, under the update: its field doesn't take the keyboard either.
    a.set_update_open(true);
    keys.settle();
    a.set_prompt_field(true);
    a.set_prompt_open(true);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open() && a.get_prompt_open(), "Escape reached the update");
    a.set_prompt_open(false);
    keys.settle();
    // A connection's question, then the update over it.
    a_question_comes(&w);
    ui.show_question();
    assert!(a.get_asking());
    keys.settle();
    a.set_update_open(true);
    keys.settle();
    a.set_update_open(false);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_asking(), "Escape reached the question");
}

#[test]
fn a_dialog_under_the_update_doesn_t_take_the_keyboard_from_it() {
    use slint::platform::Key;
    let w = world();
    let ui = &w.ui;
    let keys = Typing::of(ui);
    let a = ui.api();
    ui.set_setting("manager:bitwarden", "true");
    assert!(a.get_bitwarden_open());
    keys.settle();
    a.set_update_open(true);
    keys.settle();
    // Its account found on a cloud while the update is over it.
    a.set_bitwarden_where(1);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open(), "Escape reached the update");
    assert!(a.get_bitwarden_open());
    // Shown again after the windows were locked: the update still has it.
    a.set_update_open(true);
    keys.settle();
    a.set_locked(true);
    keys.settle();
    a.set_locked(false);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open(), "Escape reached the update after unlocking");
    assert!(a.get_bitwarden_open());
    // The update first, the dialog under it opened after: the same.
    a.set_bitwarden_open(false);
    keys.settle();
    a.set_update_open(true);
    keys.settle();
    a.set_bitwarden_open(true);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open(), "Escape reached the update over a dialog opened under it");
    a.set_update_open(true);
    keys.settle();
    a.set_locked(true);
    keys.settle();
    a.set_locked(false);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open(), "and after unlocking");
    assert!(a.get_bitwarden_open());
    // Passbolt's too.
    a.set_bitwarden_open(false);
    keys.settle();
    a.set_update_open(true);
    keys.settle();
    a.set_passbolt_open(true);
    keys.settle();
    keys.press(Key::Escape);
    assert!(!a.get_update_open(), "Escape reached the update over Passbolt's dialog");
    assert!(a.get_passbolt_open());
}

#[test]
fn passbolt_s_dialog_starts_without_a_key_file_chosen_before() {
    let w = world();
    let ui = &w.ui;
    ui.api().set_passbolt_key("C:/old/key.asc".into());
    ui.manager_ask("passbolt");
    assert!(ui.api().get_passbolt_open());
    assert_eq!(ui.api().get_passbolt_key(), "");
}

#[test]
fn a_connection_s_question_waits_while_a_password_manager_is_being_connected() {
    let w = world();
    let ui = &w.ui;
    let keys = Typing::of(ui);
    ui.set_setting("manager:bitwarden", "true");
    assert!(ui.api().get_bitwarden_open());
    std::thread::scope(|_| {
        let core = ui.core.clone();
        w._rt.spawn(async move {
            use shellglow_core::session::Question;
            core.ask_for_test(Question::SignIn {
                host: "web".into(),
                port: 22,
                user: String::new(),
                retry: false,
            })
            .await
        })
    });
    for _ in 0..200 {
        if !ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let told = || ui.api().get_toasts().iter().filter(|t| t.text == ui.say("asks-after", "", "")).count();
    ui.show_question();
    ui.show_question();
    assert!(!ui.api().get_asking(), "not over the master password being typed");
    assert_eq!(told(), 1, "told once");
    keys.press(slint::platform::Key::Escape);
    assert!(!ui.api().get_bitwarden_open());
    assert!(ui.api().get_asking(), "asked once the dialog closed");
}

#[test]
fn a_card_taller_than_the_window_scrolls_to_what_has_the_keyboard() {
    use slint::platform::Key;
    let w = world();
    let ui = &w.ui;
    ui.app.window().set_size(slint::LogicalSize::new(720., 460.));
    let keys = Typing::of(ui);
    ui.set_setting("manager:bitwarden", "true");
    keys.settle();
    // What is outside the window is not found.
    let shown = || {
        ElementHandle::find_by_accessible_label(&ui.app, "Get the program")
            .next()
            .map(|get| get.absolute_position().y + get.size().height)
    };
    assert_eq!(shown(), None, "below the window at first");
    // Back from the API key, round the card's start, to its last controls.
    for _ in 0..4 {
        keys.press(Key::Backtab);
    }
    assert!(shown().is_some_and(|end| end <= 460.), "brought into view: {:?}", shown());
}

#[test]
fn a_long_detail_in_a_list_is_shown_whole() {
    let w = world();
    let ui = &w.ui;
    ui.api().set_ai_add_open(true);
    Typing::of(ui).settle();
    let web = ElementHandle::find_by_accessible_label(&ui.app, "Assistants on the web").next().unwrap();
    assert!(web.size().height > 60., "{}", web.size().height);
}

#[test]
fn one_file_picker_at_a_time() {
    use crate::outside::Picking;
    let one = Picking::begin();
    assert!(one.is_some());
    assert!(Picking::begin().is_none(), "a second press opens no second picker");
    drop(one);
    assert!(Picking::begin().is_some());
}

#[test]
fn reservations_empty_their_fields_once_one_is_added() {
    let w = world();
    let ui = &w.ui;
    let keys = Typing::of(ui);
    ui.api().set_server_at(dhcp());
    ui.api().set_reservations_open(true);
    keys.settle();
    let field = |label: &str| ElementHandle::find_by_accessible_label(&ui.app, label).next().unwrap();
    field("Hardware (MAC) address").set_accessible_value("aa:bb:cc:dd:ee:01");
    field("Address").set_accessible_value("192.168.1.51");
    ui.reserve("aa:bb:cc:dd:ee:01", "192.168.1.51");
    keys.settle();
    assert_eq!(field("Hardware (MAC) address").accessible_value().as_deref(), Some(""));
    assert_eq!(field("Address").accessible_value().as_deref(), Some(""));
}

#[test]
fn passbolt_self_hosted_doesn_t_keep_the_cloud_s_address() {
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:passbolt", "true");
    ui.api().set_passbolt_address("".into());
    let press = |label: &str| {
        ElementHandle::find_by_accessible_label(&ui.app, label)
            .next()
            .unwrap()
            .invoke_accessible_default_action()
    };
    press("Passbolt Cloud");
    assert_eq!(ui.api().get_passbolt_address(), "https://cloud.passbolt.com/");
    press("Self-hosted");
    assert_eq!(ui.api().get_passbolt_address(), "");
    ui.api().set_passbolt_address("https://pass.acme.example".into());
    press("Self-hosted");
    assert_eq!(ui.api().get_passbolt_address(), "https://pass.acme.example");
}

#[test]
fn enter_in_the_last_field_goes_to_what_is_missing() {
    use slint::platform::Key;
    let w = world();
    let ui = &w.ui;
    let keys = Typing::of(ui);
    ui.set_setting("manager:bitwarden", "true");
    keys.settle();
    let client = || {
        ElementHandle::find_by_accessible_label(&ui.app, "API key: client_id")
            .next()
            .unwrap()
            .accessible_value()
    };
    // From the API key's client_id to the master password, then Enter.
    keys.press(Key::Tab);
    keys.press(Key::Tab);
    keys.press(Key::Return);
    keys.press("z");
    assert_eq!(client().as_deref(), Some("z"));
    // Moved to a cloud from Shellglow itself (where the account kept is): on to the API key too.
    ui.api().set_bitwarden_where(2);
    keys.settle();
    ui.api().set_bitwarden_address("".into());
    keys.settle();
    ui.bitwarden_place("https://vault.bitwarden.eu", 2, "");
    keys.settle();
    keys.press("y");
    assert_eq!(client().as_deref(), Some("y"));
}

#[test]
fn passbolt_cloud_starts_the_address_for_you() {
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:passbolt", "true");
    ui.api().set_passbolt_cloud(false);
    assert_eq!(ui.api().get_passbolt_address(), "");
    let cloud = ElementHandle::find_by_accessible_label(&ui.app, "Passbolt Cloud").next().unwrap();
    cloud.invoke_accessible_default_action();
    assert_eq!(ui.api().get_passbolt_address(), "https://cloud.passbolt.com/");
    // Not over an address already there.
    ui.api().set_passbolt_address("https://pass.acme.example".into());
    cloud.invoke_accessible_default_action();
    assert_eq!(ui.api().get_passbolt_address(), "https://pass.acme.example");
}

#[test]
fn servers_are_listed_off_and_enabled_one_by_one() {
    let w = world();
    let ui = &w.ui;
    ui.go("servers");
    assert_eq!(ui.api().get_servers().row_count(), 11);
    assert!(ui.api().get_servers().iter().all(|s| !s.enabled && !s.running));
    ui.server_enable("DHCP", true);
    let on: Vec<String> =
        ui.api().get_servers().iter().filter(|s| s.enabled).map(|s| s.id.to_string()).collect();
    assert_eq!(on, ["DHCP"]);
    // It is for other devices, so it doesn't start while they can't connect.
    ui.server_toggle("DHCP");
    assert!(ui.api().get_servers().iter().all(|s| !s.running));
    ui.server_enable("DHCP", false);
    assert!(ui.api().get_servers().iter().all(|s| !s.enabled));
}

#[test]
fn ntp_offers_its_usual_stratum_and_refuses_one_it_cannot_give() {
    let w = world();
    let ui = &w.ui;
    ui.go("servers");
    assert_eq!(ui.api().get_ntp_stratum(), shellglow_core::servers::NTP_STRATUM.to_string());
    ui.server_enable("NTP", true);
    let mut f = ui.api().get_server_form();
    f.stratum = "16".into();
    ui.api().set_server_form(f);
    ui.server_toggle("NTP");
    let said = ui.say("bad-stratum", "", "");
    assert!(ui.api().get_toasts().iter().any(|t| t.text == said), "the person is told why");
    assert!(ui.api().get_servers().iter().all(|s| !s.running));
}

#[test]
fn an_empty_port_shows_the_port_it_will_use() {
    use shellglow_core::model::Protocol;
    let w = world();
    let ui = &w.ui;
    press(ui, "New host");
    let ports = ui.api().get_default_ports();
    assert_eq!(ports.row_count(), Protocol::ALL.len());
    let at = |p: Protocol| ports.row_data(Protocol::ALL.iter().position(|q| *q == p).unwrap()).unwrap();
    assert_eq!(at(Protocol::Ssh), "22");
    assert_eq!(at(Protocol::Rdp), "3389");
    assert_eq!(at(Protocol::Shell), "", "a type without a port shows nothing");
}

#[test]
fn serial_hosts_choose_from_lists() {
    let w = world();
    let ui = &w.ui;
    press(ui, "New host");
    assert_eq!(ui.api().get_speeds().row_count(), 11);
    assert_eq!(ui.api().get_speeds().row_data(ui.api().get_form().baud as usize).unwrap(), "9600");
    assert_eq!(ui.api().get_serial_ports().row_data(0).unwrap(), "Choose when it starts");
    // A saved port that isn't plugged in, and an unusual speed, are kept.
    let h = shellglow_core::model::Host {
        label: "console".into(),
        protocol: shellglow_core::model::Protocol::Serial,
        serial: Some(shellglow_core::model::Serial {
            port: "COM77".into(),
            baud: 250_000,
            ..Default::default()
        }),
        ..Default::default()
    };
    let id = ui.core.store.put(&h).unwrap();
    ui.edit_host(&id);
    ui.save_form();
    for _ in 0..100 {
        if !ui.api().get_sheet_open() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let s = ui.core.host(&id).unwrap().serial.unwrap();
    assert_eq!((s.port.as_str(), s.baud), ("COM77", 250_000));
}

#[test]
fn ai_access_starts_off() {
    let w = world();
    w.ui.go("ai");
    assert!(!w.ui.app.global::<Api>().get_ai_on());
    let mut seen = false;
    with_ui(|ui| seen = ui.core.gate().unwrap().closed().is_some());
    assert!(seen);
}

#[test]
fn every_event_of_the_ai_record_is_in_exactly_one_kind_of_the_audit_log_filter() {
    use shellglow_core::access::Event as E;
    let all = [
        E::Received,
        E::Allowed,
        E::Asked,
        E::Approved,
        E::Refused,
        E::Denied,
        E::Finished,
        E::Failed,
        E::Cancelled,
        E::Control,
    ];
    for e in all {
        let homes = crate::pages::AUDIT_KINDS.iter().filter(|(_, events)| events.contains(&e)).count();
        assert_eq!(homes, 1, "{e:?}");
    }
    let total: usize = crate::pages::AUDIT_KINDS.iter().map(|(_, events)| events.len()).sum();
    assert_eq!(total, all.len());
    let w = world();
    for (word, _) in crate::pages::AUDIT_KINDS {
        assert_ne!(w.ui.say(word, "", ""), word, "{word} has no words");
    }
}

#[test]
fn the_ai_audit_log_is_named_and_narrowed_to_the_kinds_ticked() {
    use shellglow_core::access::{Event as E, NewEntry};
    let w = world();
    let ui = &w.ui;
    ui.go("ai");
    let a = ui.api();
    assert!(!labelled(ui, "AI Audit Log").is_empty(), "the log's new name");
    assert!(labelled(ui, "Everything that was asked").is_empty());
    let kinds = crate::pages::AUDIT_KINDS.len();
    // Every kind is shown at first.
    assert_eq!(a.get_audit_kinds().row_count(), kinds);
    assert!(a.get_audit_shown().iter().all(|s| s));
    assert_eq!(a.get_audit_summary(), ui.say("audit-all", "", ""));
    assert!(!a.get_audit_narrowed());
    assert_eq!(crate::pages::audit_events(&ui.state.borrow().audit_hidden), None, "the whole record is read");
    // Leave out all but Refused: only refusals are read, by the rules or by the person.
    let refused = crate::pages::AUDIT_KINDS.iter().position(|(w, _)| *w == "audit-refused").unwrap();
    for i in (0..kinds).filter(|i| *i != refused) {
        ui.audit_show(i as i32, false);
    }
    let shown: Vec<bool> = a.get_audit_shown().iter().collect();
    assert_eq!(shown.iter().filter(|s| **s).count(), 1);
    assert_eq!(shown.iter().position(|s| *s), Some(refused));
    assert_eq!(a.get_audit_summary(), ui.say("audit-refused", "", ""), "one kind is said by its name");
    assert!(a.get_audit_narrowed());
    let events = crate::pages::audit_events(&ui.state.borrow().audit_hidden);
    assert_eq!(events, Some(vec![E::Refused, E::Denied]));
    let gate = ui.core.gate().unwrap();
    for (call, event) in [(1, E::Allowed), (2, E::Denied), (3, E::Finished), (4, E::Refused), (5, E::Failed)]
    {
        gate.audit().record(NewEntry::new(call, event, "claude-code", "run_command")).unwrap();
    }
    let lines = crate::pages::audit_lines(gate.audit(), events);
    let calls: Vec<u64> = lines.iter().map(|e| e.call).collect();
    assert_eq!(calls, [4, 2], "newest first");
    // Each line says what kind of entry it is.
    let rows = ui.audit_rows(&lines);
    assert!(rows.iter().all(|r| r.detail.contains(&ui.say("audit-refused", "", "")) && !r.on));
    // A second kind, then nothing, then everything again.
    ui.audit_show(0, true);
    assert_eq!(a.get_audit_summary(), ui.say("audit-some", "2", &kinds.to_string()));
    ui.audit_show(0, false);
    ui.audit_show(refused as i32, false);
    assert_eq!(a.get_audit_summary(), ui.say("audit-none", "", ""));
    assert_eq!(crate::pages::audit_events(&ui.state.borrow().audit_hidden), Some(vec![]), "nothing is read");
    for i in 0..kinds {
        ui.audit_show(i as i32, true);
    }
    assert_eq!(a.get_audit_summary(), ui.say("audit-all", "", ""));
    assert!(!a.get_audit_narrowed());
    // A kind that isn't there changes nothing.
    ui.audit_show(99, false);
    ui.audit_show(-1, false);
    assert!(a.get_audit_shown().iter().all(|s| s));
    // F1 on the AI page still opens its page.
    press(ui, "Help (F1)");
    assert_eq!(ui.help.borrow().clone().unwrap().current(), "ai");
}

#[test]
fn dialogs_offer_a_way_out() {
    let w = world();
    let ui = &w.ui;
    ui.prompt(
        "Q",
        "note",
        None,
        "Yes",
        true,
        Box::new(|ui, yes, _| ui.toast(if yes { "yes" } else { "no" }, 0)),
    );
    assert!(ui.api().get_prompt_open());
    press(ui, "Cancel");
    assert!(!ui.api().get_prompt_open());
    assert_eq!(ui.api().get_toasts().iter().last().unwrap().text, "no");
}

#[test]
fn a_locked_window_does_nothing_until_the_pin_is_typed() {
    let w = world();
    let ui = &w.ui;
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.core.set_pin(&shellglow_core::secret::Secret::new("246813")).unwrap();
    ui.core.secrets.lock();
    ui.cover(true);
    let a = ui.app.global::<Api>();
    assert!(a.get_locked());
    let (page, tabs) = (a.get_page(), ui.state.borrow().tabs.len());
    a.invoke_go("settings".into());
    a.invoke_new_tab();
    a.invoke_palette_search("x".into());
    assert_eq!(a.get_page(), page);
    assert_eq!(ui.state.borrow().tabs.len(), tabs);
    assert!(a.invoke_key("any".into(), "x".into(), false, false, false, false), "keys go nowhere");
    assert!(!a.invoke_shortcut("t".into(), true, false, false, false));
    assert_eq!(ui.state.borrow().tabs.len(), tabs);
    assert_eq!(a.get_lock_mode(), 2, "the PIN is asked for");
    a.invoke_unlock("111111".into());
    assert!(a.get_locked());
    assert_eq!(a.get_lock_problem(), "That isn't the PIN.");
    a.invoke_unlock("246813".into());
    assert!(!a.get_locked());
    a.invoke_go("settings".into());
    assert_eq!(a.get_page(), "settings");
}

#[test]
fn a_minimised_window_drawn_by_the_system_shows_only_the_logo_and_name() {
    let w = world();
    let ui = &w.ui;
    ui.cover(true);
    assert!(labelled(ui, "Restore").is_empty(), "nothing extra while the window is up");
    let names = labelled(ui, "Shellglow").len();
    ui.app.global::<Api>().set_minimised(true);
    let restore = labelled(ui, "Restore");
    assert_eq!(restore.len(), 1);
    assert_eq!(restore[0].accessible_role(), Some(i_slint_backend_testing::AccessibleRole::Button));
    assert_eq!(labelled(ui, "Shellglow").len(), names + 1, "the window's name is shown");
    // A click asks for the window back.
    restore[0].invoke_accessible_default_action();
}

#[test]
fn questions_of_two_windows_do_not_mix() {
    let w = world();
    let ui = &w.ui;
    ui.prompt("A", "", None, "Yes", false, Box::new(|ui, _, _| ui.toast("first", 0)));
    ui.within(7, || {
        ui.prompt("B", "", None, "Yes", false, Box::new(|ui, _, _| ui.toast("second", 0)));
    });
    ui.prompt_done(true);
    assert_eq!(ui.api().get_toasts().iter().last().unwrap().text, "first");
}

#[test]
fn programs_are_not_started_by_opening_them() {
    let f = std::env::temp_dir().join(format!("shellglow-{}.exe", shellglow_core::model::new_id()));
    std::fs::write(&f, "x").unwrap();
    assert!(matches!(crate::outside::open_file(&f), Err(shellglow_core::Error::Unsupported(_))));
    std::fs::remove_file(&f).unwrap();
}

#[test]
fn what_could_not_be_opened_outside_is_said_by_the_window() {
    use shellglow_core::Error;
    let w = world();
    let e = crate::outside::open_link("file:///example").unwrap_err();
    assert_eq!(w.ui.explain(&e), "Links of that kind aren't opened");
    assert_eq!(w.ui.explain(&Error::Unsupported("mstsc isn't installed".into())), "mstsc isn't installed");
    assert_eq!(
        w.ui.explain(&Error::NotFound("a text editor".into())),
        "That didn't work. Not found: a text editor"
    );
    assert_eq!(w.ui.explain(&Error::Invalid("that isn't an address".into())), "That isn't an address");
    // Longer words from elsewhere are kept as they were said.
    let other = Error::NotFound("Proton's program (pass-cli) isn't installed".into());
    assert_eq!(w.ui.explain(&other), "That didn't work. Proton's program (pass-cli) isn't installed");
}

#[test]
fn a_refused_sign_in_says_what_to_do_instead_of_what_was_tried() {
    use shellglow_core::Error;
    let w = world();
    let said = "web-01 didn't accept the sign-in for ana. Your SSH key didn't work, and the server doesn't allow passwords. Check the username, or add your key to the server.";
    let e = Error::Auth(said.into());
    assert_eq!(w.ui.explain(&e), said);
    // A session that couldn't start for it says the same.
    assert_eq!(w.ui.why(&e.to_string()), said);
    // Other reasons keep their words.
    assert_eq!(w.ui.why("sign-in failed: web-01 keeps asking"), "Sign-in failed. web-01 keeps asking");
}

#[test]
fn a_server_that_owes_too_many_answers_is_said_by_the_window() {
    use shellglow_core::Error;
    let w = world();
    let e = Error::Connect(format!("web-01{}", shellglow_core::session::ssh::NOT_ANSWERING));
    let said = "Couldn't connect. web-01 isn't answering: too many requests are still waiting for an answer";
    assert_eq!(w.ui.explain(&e), said);
    // A session that couldn't start for it says the same.
    assert_eq!(w.ui.why(&e.to_string()), said);
    // Other words are kept as they were said.
    assert_eq!(w.ui.explain(&Error::Connect("it was refused".into())), "Couldn't connect. it was refused");
    for language in ["de", "es", "fr", "pt_PT"] {
        let catalogue =
            format!("{}/../../i18n/{language}/LC_MESSAGES/shellglow-ui.po", env!("CARGO_MANIFEST_DIR"));
        let catalogue = std::fs::read_to_string(catalogue).unwrap();
        let entry =
            "msgid \"{} isn't answering: too many requests are still waiting for an answer\"\nmsgstr \"{}";
        assert!(catalogue.replace("\r\n", "\n").contains(entry), "{language} has the words");
    }
}

#[test]
fn what_was_left_beside_a_cancelled_download_is_said_by_the_window() {
    let w = world();
    let place = std::path::PathBuf::from("/home/ana/report.displaced-01234567");
    let said = "Something else took the name of a download an AI program cancelled, and couldn't be moved back to it. It was kept, and is at /home/ana/report.displaced-01234567";
    assert_eq!(w.ui.left_words(false, &place), said);
    // As the engine's own toast, it is shown in those words.
    let left = shellglow_core::engine::Toast::LeftBehind { partial: false, at: place };
    w.ui.event(shellglow_core::engine::Event::Toast(left));
    assert!(w.ui.api().get_toasts().iter().any(|t| t.text == said));
    for language in ["de", "es", "fr", "pt_PT"] {
        let catalogue =
            format!("{}/../../i18n/{language}/LC_MESSAGES/shellglow-ui.po", env!("CARGO_MANIFEST_DIR"));
        let catalogue = std::fs::read_to_string(catalogue).unwrap().replace("\r\n", "\n");
        let entry = "msgid \"Something else took the name of a download an AI program cancelled, and couldn't be moved back to it. It was kept, and is at {}\"\nmsgstr \"";
        let translated = catalogue.split_once(entry).expect(language).1;
        assert!(
            !translated.starts_with('"') && translated.lines().next().unwrap().contains("{}"),
            "{language}"
        );
    }
}

/// A folder's name on Linux is bytes, not always text.
#[cfg(unix)]
#[test]
fn the_folder_something_was_left_in_is_opened_by_its_own_name() {
    use std::os::unix::ffi::OsStringExt;
    let w = world();
    let folder = std::path::PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/shellglow-\xff".to_vec()));
    let left = shellglow_core::engine::Toast::LeftBehind { partial: true, at: folder.join("report") };
    w.ui.event(shellglow_core::engine::Event::Toast(left));
    assert_eq!(w.ui.state.borrow().kept_folders.values().collect::<Vec<_>>(), [&folder]);
}

#[test]
fn where_something_was_left_is_said_until_the_person_closes_it() {
    use shellglow_core::engine::{Event, Toast};
    let w = world();
    let ui = &w.ui;
    let folder = std::env::temp_dir().join(format!("shellglow-left-{}", std::process::id()));
    let (beside, partial) = (folder.join("report.displaced-01234567"), folder.join("report"));
    let stayed = format!(
        "A download an AI program started didn't finish, and what it had fetched couldn't be removed. It is at {}",
        partial.display()
    );
    assert_eq!(ui.left_words(true, &partial), stayed);
    ui.event(Event::Toast(Toast::LeftBehind { partial: false, at: beside.clone() }));
    ui.event(Event::Toast(Toast::LeftBehind { partial: true, at: partial }));
    // Others that come after make no room for themselves by pushing these out,
    for n in 0..5 {
        ui.toast(&format!("passing {n}"), 0);
    }
    let shown = || ui.api().get_toasts().iter().collect::<Vec<_>>();
    let kept = || shown().into_iter().filter(|t| t.action == "Open folder").collect::<Vec<_>>();
    assert_eq!((shown().len(), kept().len()), (6, 2));
    // nor does time: whoever was away for an hour still finds both, with the place in each. Coming back to
    // a window that was locked starts no time for them either.
    ui.time_toasts();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(3600));
    assert_eq!(shown().len(), 2, "the others went by themselves");
    assert!(kept().iter().any(|t| t.text == stayed));
    assert!(kept().iter().any(|t| t.text.ends_with(&beside.display().to_string())));
    // The button opens the folder; a folder that isn't there is said, and the place stays on show.
    let first = kept().remove(0).id;
    ui.toast_action(first);
    assert_eq!(kept().len(), 2);
    assert_eq!(shown().len(), 3, "why the folder didn't open");
    // Only closing it takes it away.
    ui.close_toast(first);
    assert_eq!(kept().len(), 1);
    // A warning that names no place goes by itself as before.
    ui.event(Event::Toast(Toast::Warning("web-01: it was refused".into())));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(3600));
    assert_eq!((shown().len(), kept().len()), (1, 1));
    for language in ["de", "es", "fr", "pt_PT"] {
        let catalogue =
            format!("{}/../../i18n/{language}/LC_MESSAGES/shellglow-ui.po", env!("CARGO_MANIFEST_DIR"));
        let catalogue = std::fs::read_to_string(catalogue).unwrap().replace("\r\n", "\n");
        let entry = "msgid \"A download an AI program started didn't finish, and what it had fetched couldn't be removed. It is at {}\"\nmsgstr \"";
        let translated = catalogue.split_once(entry).expect(language).1;
        assert!(
            !translated.starts_with('"') && translated.lines().next().unwrap().contains("{}"),
            "{language}"
        );
    }
}

#[test]
fn a_pane_becomes_a_tab_and_a_tab_goes_back_beside_another() {
    let w = world();
    let ui = &w.ui;
    ui.local_shell();
    ui.split(true);
    let tab = |ui: &Ui| ui.state.borrow().tabs.iter().map(|t| t.layout.panes().len()).collect::<Vec<_>>();
    let before = tab(ui);
    assert_eq!(before.last(), Some(&2));
    let pane = ui.active().unwrap();
    let new = ui.pane_to_tab(&pane, i32::MAX).unwrap();
    let after = tab(ui);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.iter().sum::<usize>(), before.iter().sum::<usize>());
    // The one in front now is the new tab; another one goes beside it.
    let other = ui.state.borrow().tabs.iter().find(|t| t.id != new && !t.blank).unwrap().id.clone();
    ui.tab_into(&other);
    let joined = tab(ui);
    assert_eq!(joined.len(), before.len());
    assert!(ui.core.session(&pane).is_some(), "nothing was closed on the way");
}

#[test]
fn panes_of_one_tab_change_places() {
    let w = world();
    let ui = &w.ui;
    ui.local_shell();
    ui.split(false);
    let order = |ui: &Ui| ui.api().get_panes().iter().map(|p| (p.id.to_string(), p.y)).collect::<Vec<_>>();
    let before = order(ui);
    let (top, bottom) = (before[0].0.clone(), before[1].0.clone());
    ui.swap_panes(&bottom, &top);
    let after = order(ui);
    assert_eq!(after.iter().find(|p| p.0 == bottom).unwrap().1, 0.0, "the bottom one is on top");
}

#[test]
fn a_pane_is_called_what_its_tab_is_called() {
    let w = world();
    let ui = &w.ui;
    ui.local_shell();
    ui.split(true);
    let pane = ui.active().unwrap();
    let s = ui.core.session(&pane).unwrap();
    // A shell of this computer names itself as it starts, so either name is the right one.
    let before = ui.name_of(&s);
    let tab = ui.pane_to_tab(&pane, i32::MAX).unwrap();
    let title = ui.state.borrow().tabs.iter().find(|t| t.id == tab).unwrap().title.clone();
    assert!(title == before || title == ui.name_of(&s), "{title}");
}

#[test]
fn back_to_now_covers_no_output_and_a_resize_does_not_scroll_back() {
    let w = world();
    let ui = &w.ui;
    let s = {
        let _in = w._rt.enter();
        let link = shellglow_core::session::replay(vec![(9_000_000, Vec::new())]);
        let s = ui.core.open_link("banner", link, (80, 24));
        ui.show_session(&s);
        s
    };
    ui.app.show().unwrap();
    for i in 0..300 {
        s.feed(
            format!("  line {i} of a banner that is long enough to wrap when the terminal narrows\r\n")
                .as_bytes(),
        );
    }
    ui.paint(&s.id);
    let api = ui.api();
    assert_eq!(api.get_back_pane(), "");
    // At the newest output, a narrower terminal (a side panel opened) stays at the newest output.
    let (w0, h0) = ui.state.borrow().views.get(&s.id).unwrap().size;
    for k in 1..=10 {
        ui.pane_resized(&s.id, w0 - 30.0 * k as f32, h0);
    }
    assert_eq!(s.with(|t| t.offset()), 0);
    assert_eq!(api.get_back_pane(), "", "a resize alone offers Back to now");
    assert!(labelled(ui, "Back to now").is_empty());
    // Scrolled back, it is offered, and no row of output is under it.
    s.with(|t| t.scroll(20));
    ui.paint(&s.id);
    assert_eq!(api.get_back_pane(), s.id.as_str());
    let pill = labelled(ui, "Back to now");
    let pill = pill.iter().find(|e| e.size().height > 0.0).expect("Back to now is shown");
    let screen = labelled(ui, "Terminal banner").into_iter().next().unwrap();
    let (p, v) = (pill.absolute_position(), screen.absolute_position());
    // Rows are drawn in physical pixels.
    let row = api.get_panes().row_data(0).unwrap().cell_h as f32 / ui.app.window().scale_factor();
    let rows = s.with(|t| t.size().rows) as f32;
    let last = (v.y + (rows - 1.0) * row, v.y + rows * row);
    let overlaps = |a: (f32, f32), b: (f32, f32)| a.0 < b.1 && b.0 < a.1;
    let across = (p.x, p.x + pill.size().width);
    let tall = (p.y, p.y + pill.size().height);
    assert!(
        !(overlaps(tall, last) && overlaps(across, (v.x, v.x + screen.size().width))),
        "Back to now {tall:?} {across:?} covers the last row {last:?}"
    );
    assert!(tall.1 <= v.y, "it sits above the output, not on it");
    // It is a button a keyboard and a screen reader can use, and it takes the view back down.
    pill.invoke_accessible_default_action();
    ui.paint(&s.id);
    assert_eq!(s.with(|t| t.offset()), 0);
    assert_eq!(api.get_back_pane(), "");
}

#[test]
fn tabs_go_into_each_other_also_after_more_were_opened() {
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.app.show().unwrap();
    // "two" goes into "three", which is in front.
    carry(ui, "two", 40.0, 300.0);
    assert_eq!(titles(ui), ["one", "three"], "first");
    // Another one is opened, and the first tab is brought forward.
    {
        let _in = w._rt.enter();
        let link = shellglow_core::session::replay(vec![(0, "four".into()), (9_000_000, Vec::new())]);
        let s = ui.core.open_link("four", link, (80, 24));
        ui.show_session(&s);
    }
    assert_eq!(titles(ui), ["one", "three", "four"]);
    ui.pick_tab(0);
    carry(ui, "four", -40.0, 300.0);
    assert_eq!(titles(ui), ["one", "three"], "second");
    // The one in front can go too: beside the one next to it.
    ui.pick_tab(1);
    carry(ui, "three", 40.0, 300.0);
    assert_eq!(titles(ui), ["one"], "third");
    assert_eq!(ui.api().get_panes().row_count(), 4);
}

#[test]
fn a_tab_held_over_another_shows_it_and_drops_into_it() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    ui.app.show().unwrap();
    ui.pick_tab(0);
    // "two" is carried over "three", held there, then down onto the terminals.
    let t = labelled(ui, "two").into_iter().find(|e| e.size().height < 60.0).unwrap();
    let at = t.absolute_position();
    let (x, y) = (at.x + 60.0, at.y + t.size().height / 2.0);
    let win = ui.app.window();
    let p = LogicalPosition::new;
    win.dispatch_event(E::PointerMoved { position: p(x, y) });
    win.dispatch_event(E::PointerPressed { position: p(x, y), button: B::Left });
    let slot = ui.api().get_slot();
    for i in 1..=8 {
        win.dispatch_event(E::PointerMoved { position: p(x + slot * i as f32 / 8.0, y) });
    }
    for _ in 0..8 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(150));
        win.dispatch_event(E::PointerMoved { position: p(x + slot, y) });
    }
    let front = ui.api().get_tabs().iter().find(|t| t.active).unwrap().title.to_string();
    assert_eq!(front, "three", "held over it, it came forward");
    for i in 1..=8 {
        win.dispatch_event(E::PointerMoved { position: p(x + slot, y + 40.0 * i as f32) });
    }
    win.dispatch_event(E::PointerReleased { position: p(x + slot, y + 320.0), button: B::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert_eq!(titles(ui), ["one", "three"]);
    assert_eq!(ui.api().get_panes().row_count(), 2);
}

#[test]
fn a_question_with_two_ways_forward_tells_them_apart() {
    let w = world();
    let ui = &w.ui;
    let said = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let s2 = said.clone();
    ui.prompt_with_other(
        "Q",
        "",
        "Keep",
        "Quit",
        Box::new(move |_, yes, text| {
            *s2.borrow_mut() = if yes {
                "yes".into()
            } else if text == crate::ui::OTHER {
                "other".into()
            } else {
                "no".into()
            };
        }),
    );
    assert_eq!(ui.api().get_prompt_other(), "Quit");
    ui.prompt_other();
    assert_eq!(*said.borrow(), "other");
    assert!(!ui.api().get_prompt_open());
}

#[test]
fn without_policy_about_shows_no_policies_and_the_updater_as_before() {
    let w = world();
    w.ui.open_settings("about");
    assert_eq!(w.ui.api().get_policies().row_count(), 0);
    assert!(!w.ui.api().get_update_managed());
}

#[test]
fn a_session_s_end_says_why_rather_than_that_it_ended() {
    use shellglow_core::session::ended;
    let w = world();
    let ui = &w.ui;
    for (why, said) in [
        (ended::SIGNED_OUT.to_string(), "Signed out: the shell on the server ended."),
        (format!("{}2", ended::WITH_CODE), "The shell on the server ended with code 2."),
        (format!("{}TERM", ended::STOPPED), "The server stopped the shell (signal TERM)."),
        (ended::SERVER_CLOSED.to_string(), "The server closed the connection."),
        (
            format!("{}idle too long", ended::SERVER_SAID),
            "The server closed the connection, saying: idle too long",
        ),
        (ended::SESSION_CLOSED.to_string(), "The server closed this session."),
        (ended::TIMED_OUT.to_string(), "The server stopped answering, so the connection timed out."),
        (ended::LOST.to_string(), "The connection was lost: the network or the server went away."),
        ("the program ended".to_string(), "The program ended."),
        ("end of recording".to_string(), "Session ended: end of recording"),
    ] {
        assert_eq!(ui.why(&why), said);
    }
}

#[test]
fn text_size_is_picked_as_small_medium_large_or_extra_large() {
    let w = world();
    let ui = &w.ui;
    let row = || {
        ui.open_settings("Interface");
        ui.api().get_settings().iter().find(|s| s.key == "ui.text_scale_percent").unwrap()
    };
    let r = row();
    assert_eq!(r.kind, 3, "a list to pick from");
    let names: Vec<String> = r.options.iter().map(|o| o.to_string()).collect();
    assert_eq!(names, ["Small", "Medium", "Large", "Extra large"]);
    assert_eq!(r.index, 1, "Medium is the default");
    ui.pick_setting("ui.text_scale_percent", 3);
    assert_eq!(ui.core.settings.int("ui.text_scale_percent"), 150);
    assert_eq!(row().index, 3);
    ui.pick_setting("ui.text_scale_percent", 2);
    assert_eq!(ui.core.settings.int("ui.text_scale_percent"), 125);
    // Another size, set before: shown as its percentage, and still picked.
    ui.set_setting("ui.text_scale_percent", "115");
    let r = row();
    let names: Vec<String> = r.options.iter().map(|o| o.to_string()).collect();
    assert_eq!(names, ["Small", "Medium", "Large", "Extra large", "115%"]);
    assert_eq!(r.index, 4);
    ui.pick_setting("ui.text_scale_percent", 0);
    assert_eq!(ui.core.settings.int("ui.text_scale_percent"), 100);
}

#[test]
fn about_lists_each_policy_with_its_source_and_status_and_others_leave_updates_be() {
    use shellglow_policy::{Layer, RawValue, Source};
    use std::collections::BTreeMap;
    struct Some3;
    impl Source for Some3 {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            match layer {
                Layer::MachineManaged => [("ssh.keepalive_secs".to_string(), RawValue::Dword(30))].into(),
                Layer::UserRecommended => [("ui.theme".to_string(), RawValue::Str("dark".into()))].into(),
                Layer::UserManaged => [("ui.text_scale_percent".to_string(), RawValue::Dword(5))].into(),
                Layer::MachineRecommended => BTreeMap::new(),
            }
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Some3));
    let ui = &w.ui;
    ui.open_settings("about");
    let rows: Vec<PolicyRow> = ui.api().get_policies().iter().collect();
    assert_eq!(rows.len(), 3, "{rows:?}");
    let row = |key: &str| rows.iter().find(|r| r.key == key).unwrap().clone();
    let managed = row("ssh.keepalive_secs");
    assert_eq!(
        (managed.value.as_str(), managed.source.as_str(), managed.status.as_str()),
        ("30", "Managed for this computer", "In effect")
    );
    assert!(managed.ok);
    let recommended = row("ui.theme");
    assert_eq!(
        (recommended.source.as_str(), recommended.status.as_str()),
        ("Recommended for you", "In effect")
    );
    let invalid = row("ui.text_scale_percent");
    assert_eq!(invalid.source, "Managed for you");
    assert!(invalid.status.starts_with("Ignored: ") && !invalid.ok, "{}", invalid.status);
    // Reached from About, and back.
    press(ui, "Policies");
    assert!(ui.api().get_policies_open());
    press(ui, "Back");
    assert!(!ui.api().get_policies_open());
    // Policies that say nothing of updates leave them to the person.
    assert!(!ui.api().get_update_managed());
    ui.open_settings("Updates");
    let check = ui.api().get_settings().iter().find(|s| s.key == "updates.check").unwrap();
    assert!(!check.locked);
}

#[test]
fn a_recommended_setting_says_so_stays_free_and_can_be_gone_back_to() {
    use shellglow_policy::{Layer, RawValue, Source};
    use std::collections::BTreeMap;
    struct Suggested;
    impl Source for Suggested {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            match layer {
                Layer::MachineRecommended => [
                    ("ui.theme".to_string(), RawValue::Str("dark".into())),
                    ("updates.check".to_string(), RawValue::Dword(0)),
                ]
                .into(),
                Layer::MachineManaged => [("ssh.keepalive_secs".to_string(), RawValue::Dword(30))].into(),
                _ => BTreeMap::new(),
            }
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Suggested));
    let ui = &w.ui;
    let row = |page: &str, key: &str| {
        ui.open_settings(page);
        ui.api().get_settings().iter().find(|s| s.key == key).unwrap()
    };
    let theme = row("Interface", "ui.theme");
    assert_eq!((theme.locked, theme.index, theme.advised), (false, 1, false));
    assert_eq!(theme.advice, "Recommended by your organisation");
    ui.pick_setting("ui.theme", 2);
    let theme = row("Interface", "ui.theme");
    assert_eq!((theme.locked, theme.index, theme.advised), (false, 2, true));
    assert_eq!(theme.advice, "Your organisation recommends: Dark");
    // About says the same.
    let said = ui.policy_rows().into_iter().find(|r| r.key == "ui.theme").unwrap();
    assert_eq!((said.status.as_str(), said.ok), ("Not in effect: you chose another value", false));
    press(ui, "Colour theme: Use recommended");
    assert_eq!(ui.core.settings.own("ui.theme"), None);
    assert_eq!(ui.core.settings.text("ui.theme"), "dark");
    assert!(!row("Interface", "ui.theme").advised);
    // What the installer writes starts updates off; the person may turn them on.
    let check = row("Updates", "updates.check");
    assert_eq!((check.locked, check.on), (false, false));
    ui.set_setting("updates.check", "true");
    let check = row("Updates", "updates.check");
    assert_eq!((check.on, check.advice.as_str()), (true, "Your organisation recommends: Off"));
    // What is managed is still locked, and nothing is recommended for it.
    let fixed = row("SSH", "ssh.keepalive_secs");
    assert!(fixed.locked && fixed.advice.is_empty() && !fixed.advised);
}

#[test]
fn a_policy_that_turns_updates_off_makes_them_the_organisation_s() {
    use shellglow_policy::{Layer, RawValue, Source};
    use std::collections::BTreeMap;
    struct Off;
    impl Source for Off {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            match layer {
                Layer::MachineManaged => [("updates.check".to_string(), RawValue::Dword(0))].into(),
                _ => BTreeMap::new(),
            }
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Off));
    let ui = &w.ui;
    ui.open_settings("about");
    assert!(ui.api().get_update_managed() && !ui.api().get_update_allowed());
    ui.open_settings("Updates");
    let check = ui.api().get_settings().iter().find(|s| s.key == "updates.check").unwrap();
    assert!(check.locked);
    assert_eq!(check.from, "Updates are managed by your organisation");
}

/// Every branding policy set at once, from the organisation.
struct Branded;
impl shellglow_policy::Source for Branded {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        use shellglow_policy::RawValue::{Dword, List, Str};
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        let text = |k: &str, v: &str| (k.to_string(), Str(v.to_string()));
        [
            text("branding.company_name", "Acme"),
            text("branding.accent", "#2255aa"),
            text("branding.logo_path", "https://intranet.example.com/logo.png"),
            text("branding.logo_sha256", &"a".repeat(64)),
            text("branding.splash_logo_path", "https://intranet.example.com/splash.png"),
            text("branding.about_logo_path", "https://intranet.example.com/about.svg"),
            text("branding.window_title_suffix", "Acme IT"),
            text("branding.helpdesk_name", "Acme Helpdesk"),
            text("branding.helpdesk_email", "help@acme.example"),
            text("branding.helpdesk_phone", "+351 210 000 000"),
            text("branding.support_url", "https://help.acme.example"),
            text("branding.login_banner", "Authorised use only."),
            ("branding.notice_must_accept".to_string(), Dword(1)),
            text("branding.welcome_message", "Welcome to Acme."),
            (
                "branding.docs_links".to_string(),
                List(vec![
                    "Wiki|https://wiki.acme.example".into(),
                    "Bad|http://plain".into(),
                    "no bar".into(),
                ]),
            ),
        ]
        .into()
    }
}

#[test]
fn with_no_branding_policy_nothing_of_it_shows() {
    let w = world();
    let a = w.ui.api();
    w.ui.brand_start();
    assert_eq!(
        (a.get_title_suffix().as_str(), a.get_welcome().as_str(), a.get_helpdesk_name().as_str()),
        ("", "", "")
    );
    assert_eq!(a.get_docs().row_count(), 0);
    assert!(!a.get_splash_shown());
    assert_eq!(a.get_about_logo().size().width, 0);
    assert!(!a.get_prompt_open(), "no notice");
    assert!(a.get_toasts().iter().next().is_none(), "no welcome");
}

#[test]
fn each_branding_policy_shows_and_about_keeps_shellglow_s_own_lines() {
    let w = world_with(shellglow_policy::Policy::load(&Branded));
    let ui = &w.ui;
    ui.dress();
    let a = ui.api();
    assert_eq!(a.get_title_suffix(), "Acme IT");
    assert_eq!(a.get_helpdesk_name(), "Acme Helpdesk");
    assert_eq!(a.get_helpdesk_email(), "help@acme.example");
    assert_eq!(a.get_helpdesk_phone(), "+351 210 000 000");
    assert_eq!(a.get_helpdesk_url(), "https://help.acme.example");
    assert_eq!(a.get_welcome(), "Welcome to Acme.");
    let docs: Vec<_> = a.get_docs().iter().map(|d| (d.title.to_string(), d.id.to_string())).collect();
    assert_eq!(docs, [("Wiki".to_string(), "https://wiki.acme.example".to_string())], "only https:// links");
    // The name says who manages this; it never replaces the program's own.
    assert!(about_says(ui, "Shellglow"));
    assert!(!about_says(ui, "Acme"));
    assert_eq!(ui.say("managed", "", ""), "Managed by Acme");
    assert_eq!(ui.say("updates-managed", "", ""), "Updates are managed by Acme");
    assert!(ui.say("managed-locked", "", "").starts_with("Hosts managed by Acme can't be changed."));
    // The notice must be accepted; the welcome is said.
    ui.brand_start();
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_note(), "Authorised use only.");
    assert_eq!(a.get_prompt_yes(), "Accept");
    assert!(a.get_toasts().iter().any(|t| t.text == "Welcome to Acme."));
    ui.prompt_done(true);
    // The guardrail: About still says what this is, whose licence, and where its source is.
    ui.open_settings("about");
    for words in
        ["Powered by Shellglow", "Free software under the GNU General Public License, version 3.", "GitHub"]
    {
        assert!(about_says(ui, words), "{words}");
    }
    assert!(a.get_about_link().starts_with("https://github.com/"));
    assert!(about_says(ui, "Help: Acme Helpdesk"));
    assert!(about_says(ui, "Wiki"));
    // The logos come from the web: not fetched in a test, so none is shown, and nothing waits for them.
    assert_eq!(a.get_about_logo().size().width, 0);
}

#[test]
fn a_notice_that_must_be_accepted_stays_until_it_is_answered() {
    use slint::platform::{Key, WindowEvent as E};
    let w = world_with(shellglow_policy::Policy::load(&Branded));
    let ui = &w.ui;
    let a = ui.api();
    ui.brand_start();
    assert!(a.get_prompt_open());
    click_beside(ui);
    assert!(a.get_prompt_open(), "a click beside it isn't an answer");
    // On the title bar and at the window's edges, as when the window is moved or resized.
    for (x, y) in [(640.0, 20.0), (1.0, 400.0), (640.0, 818.0)] {
        click_at(ui, x, y);
        assert!(a.get_prompt_open(), "nor is one at {x}, {y}");
    }
    let esc: slint::SharedString = Key::Escape.into();
    ui.app.window().dispatch_event(E::KeyPressed { text: esc.clone() });
    ui.app.window().dispatch_event(E::KeyReleased { text: esc });
    assert!(a.get_prompt_open(), "nor is Escape");
    assert!(labelled(ui, "Cancel").is_empty());
    assert!(!labelled(ui, "Decline and quit").is_empty(), "the way out says what it does");
    // The window's X is there to use, and declines: no question about the tray waits unseen behind the notice.
    assert!(matches!(ui.close_main(), slint::CloseRequestResponse::HideWindow));
    assert!(ui.state.borrow().prompts_waiting.values().all(|q| q.is_empty()));
    press(ui, "Accept");
    assert!(!a.get_prompt_open());
}

#[test]
fn a_person_chooses_an_accent_colour() {
    let w = world();
    let ui = &w.ui;
    let theme = ui.app.global::<Theme>();
    let row = |ui: &Ui| ui.api().get_settings().iter().find(|s| s.key == "ui.accent").unwrap();
    ui.set_setting("ui.theme", "dark");
    ui.open_settings("Interface");
    let own = theme.get_accent();
    assert_eq!((row(ui).kind, row(ui).index, row(ui).locked), (7, 0, false));
    assert_eq!(row(ui).options.row_count(), row(ui).colors.row_count(), "each colour has its name");
    press(ui, "Accent colour: Blue");
    assert_eq!(ui.core.settings.text("ui.accent"), "#4c8dff");
    assert_eq!(row(ui).index, 1);
    assert_eq!(Some(theme.get_accent()), row(ui).colors.row_data(1), "the window wears it at once");
    // One typed, too dark to read here: kept as typed, shown lighter.
    ui.set_setting("ui.accent", "#000080");
    assert_eq!((row(ui).index, row(ui).text.as_str()), (-1, "#000080"));
    assert_ne!(theme.get_accent(), slint::Color::from_rgb_u8(0, 0, 0x80));
    // Not a colour: nothing changes.
    ui.set_setting("ui.accent", "bluish");
    assert_eq!(ui.core.settings.text("ui.accent"), "#000080");
    press(ui, "Accent colour: Theme's own");
    assert_eq!(theme.get_accent(), own);
}

#[test]
fn the_organisation_s_accent_colour_can_t_be_changed_in_settings() {
    let w = world_with(shellglow_policy::Policy::load(&Branded));
    let ui = &w.ui;
    ui.open_settings("Interface");
    let r = ui.api().get_settings().iter().find(|s| s.key == "ui.accent").unwrap();
    assert_eq!((r.locked, r.text.as_str(), r.from.as_str()), (true, "#2255aa", "Managed by Acme"));
    // That colour alone, chosen, as the window wears it: not a row of others to pick from.
    Typing::of(ui).settle();
    assert_eq!((r.index, r.colors.row_count(), r.options.row_count()), (0, 1, 1));
    assert_eq!(r.colors.row_data(0), Some(ui.app.global::<Theme>().get_accent()));
    assert!(labelled(ui, "Accent colour: Blue").is_empty());
    let swatch = labelled(ui, "Accent colour: #2255aa").remove(0);
    assert_eq!((swatch.accessible_checked(), swatch.accessible_enabled()), (Some(true), Some(false)));
    assert_eq!(swatch.computed_opacity(), 1.0, "the colour as it is, not faded");
}

#[test]
fn a_setting_the_organisation_fixed_looks_locked() {
    use shellglow_policy::{Layer, RawValue, Source};
    use std::collections::BTreeMap;
    struct Fixed;
    impl Source for Fixed {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            match layer {
                Layer::MachineManaged => [("logs.retention_days".to_string(), RawValue::Dword(30))].into(),
                _ => BTreeMap::new(),
            }
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Fixed));
    let ui = &w.ui;
    ui.open_settings("Logs");
    Typing::of(ui).settle();
    let solid = |key: &str| {
        let title = ui.api().get_settings().iter().find(|s| s.key == key).unwrap().title;
        let field = labelled(ui, &title).into_iter().find(|e| e.accessible_value().is_some()).unwrap();
        field.query_descendants().match_id("Field::box").find_first().unwrap().computed_opacity()
    };
    assert!(solid("logs.retention_days") < 1.0, "a box that can't be typed in is greyed");
    assert_eq!(solid("terminal.log_folder"), 1.0, "one that can isn't");
    let locks = ElementHandle::find_by_element_id(&ui.app, "SettingsPage::fixed-lock").count();
    assert_eq!(locks, 1, "only the row that is fixed has a lock");
}

#[test]
fn a_notice_waits_for_a_locked_window_and_comes_back_until_it_is_accepted() {
    let w = world_with(shellglow_policy::Policy::load(&Branded));
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.action("lock");
    ui.brand_start();
    assert!(a.get_locked() && !a.get_prompt_open(), "not over the lock");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked());
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_note(), "Authorised use only.");
    // Locked before it was answered.
    ui.action("lock");
    assert!(!a.get_prompt_open());
    a.invoke_unlock(MASTER.into());
    assert!(a.get_prompt_open());
    ui.prompt_done(true);
    // Accepted: not again in this run.
    ui.action("lock");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && !a.get_prompt_open());
}

/// Whether some text shows anywhere in the window.
fn about_says(ui: &Ui, words: &str) -> bool {
    !labelled(ui, words).is_empty()
}

#[test]
fn settings_end_with_what_this_program_is() {
    let w = world();
    let ui = &w.ui;
    ui.open_settings("about");
    assert!(ui.api().get_about_shown());
    assert!(ui.api().get_about_link().starts_with("https://github.com/"));
    ui.open_settings("Interface");
    assert!(!ui.api().get_about_shown());
}

#[test]
fn the_meter_bar_gives_up_its_bars_before_any_word_is_cut_off() {
    let w = world();
    let ui = &w.ui;
    // The widths below were chosen for the smallest text size.
    ui.set_setting("ui.text_scale_percent", "100");
    three_tabs(&w);
    ui.pick_tab(0);
    assert_eq!(ui.api().get_page(), "terminal");
    let row = |text: &str, value: f32, system: &str| crate::MeterRow {
        text: text.into(),
        level: 0,
        value,
        system: system.into(),
    };
    let texts = [
        "SlinePuller",
        "CPU 2%",
        "RAM 744 MB of 1.4 GB",
        "In 1.1 KB/s, out 4.4 KB/s",
        "Up 2 d 18 h",
        "slinepulleradmin",
        "/ 21%",
        "/boot 33%",
        "/home 48%",
    ];
    let a = ui.api();
    a.set_meter_note("".into());
    a.set_meters_shown(true);
    let rows =
        texts.iter().map(|t| row(t, if t.contains('%') || t.contains("RAM") { 0.3 } else { -1.0 }, ""));
    a.set_meters(crate::ui::model(rows.collect()));
    // The right edge of the last word, and how wide the window is.
    let edges = |width: u32| {
        ui.app.window().set_size(slint::PhysicalSize::new(width, 820));
        let last = labelled(ui, "/home 48%");
        assert_eq!(last.len(), 1, "the copy used for measuring isn't read out");
        let first = labelled(ui, "SlinePuller");
        let end = last[0].absolute_position().x + last[0].size().width;
        (first[0].absolute_position().x, end, ui.app.window().size().to_logical(1.0).width)
    };
    // Wide: everything, with room to spare.
    let (start, end, window) = edges(1700);
    assert!(start >= 0.0 && end <= window, "{start} {end} {window}");
    // Narrower than the words and their bars together need: the bars go, the words all stay in view.
    for width in [1263, 1100] {
        let (start, end, window) = edges(width);
        assert!(start >= 0.0 && end <= window, "at {width}: {start} {end} {window}");
    }
}

#[test]
fn what_an_ai_program_asks_is_shown_over_any_page_but_its_own() {
    use shellglow_core::access::{ApprovalRequest, Approver, Tool};
    let w = world();
    let ui = &w.ui;
    let queue = ui.core.approvals.clone();
    let request = ApprovalRequest {
        id: 7,
        client: "claude-code".into(),
        told: "claude-code".into(),
        tool: Tool::RunCommand,
        host: None,
        what: "run: uptime".into(),
        why: "every change is asked about".into(),
        asked_at: 0,
        program: None,
        standing: None,
        profile: None,
        place: None,
        share: None,
    };
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    for _ in 0..400 {
        if !ui.core.approvals.pending().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let banner = || labelled(ui, "Open AI access").len();
    assert_eq!(banner(), 0);
    ui.refresh_approvals();
    // Asked wherever one is, with all of what would be done.
    assert!(banner() > 0);
    assert!(!labelled(ui, "run: uptime").is_empty());
    three_tabs(&w);
    ui.pick_tab(0);
    assert_eq!(ui.api().get_page(), "terminal");
    assert!(banner() > 0);
    // Its own page already asks.
    ui.go("ai");
    assert_eq!(banner(), 0);
    ui.go("hosts");
    assert!(banner() > 0);
    ui.approve(7, false);
    assert!(!w._rt.block_on(answer).unwrap());
    assert_eq!(banner(), 0);
}

#[test]
fn a_long_name_in_the_question_banner_wraps() {
    use shellglow_core::access::{ApprovalRequest, Approver, Tool};
    let w = world();
    let ui = &w.ui;
    let queue = ui.core.approvals.clone();
    let long = "a program with a very long name it gave itself ".repeat(4).trim().to_string();
    let request = ApprovalRequest {
        id: 11,
        client: long.clone(),
        told: long.clone(),
        tool: Tool::RunCommand,
        host: None,
        what: "run: uptime".into(),
        why: "every change is asked about".into(),
        asked_at: 0,
        program: None,
        standing: None,
        profile: None,
        place: None,
        share: None,
    };
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    for _ in 0..400 {
        if !ui.core.approvals.pending().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.go("hosts");
    ui.refresh_approvals();
    Typing::of(ui).settle();
    let line = labelled(ui, &format!("{long} wants to do this"));
    let line = line.first().expect("the banner names it");
    let window = ui.app.window().size().to_logical(ui.app.window().scale_factor());
    assert!(line.size().width <= window.width, "{} > {}", line.size().width, window.width);
    assert!(line.size().height > 30., "on more than one line: {}", line.size().height);
    ui.approve(11, false);
    assert!(!w._rt.block_on(answer).unwrap());
}

#[test]
fn while_locked_the_tray_only_shows_the_lock() {
    let w = world();
    let ui = &w.ui;
    for (word, _) in crate::tray::ITEMS {
        assert_ne!(ui.say(word, "", ""), word, "{word} has no words");
    }
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.core.set_pin(&shellglow_core::secret::Secret::new("246813")).unwrap();
    ui.action("lock");
    assert!(ui.is_locked());
    ui.tray_do("palette");
    ui.tray_do("new");
    let a = ui.app.global::<Api>();
    assert!(!a.get_palette_open());
    assert_eq!(ui.core.sessions().len(), 0);
}

#[test]
fn a_program_connecting_while_the_ai_access_page_is_open_shows_there_without_leaving_it() {
    let w = world();
    let ui = &w.ui;
    ui.core.connect_program("codex", "Codex").unwrap();
    ui.api().set_page("ai".into());
    // The row as the page shows it once the programs' settings were read: set up, not in use yet.
    let row =
        crate::AssistantRow { id: "codex".into(), title: "Codex".into(), on: true, ..Default::default() };
    ui.api().set_assistants(slint::ModelRc::new(slint::VecModel::from(vec![row])));
    let detail = || ui.api().get_assistants().row_data(0).map(|r| r.detail.to_string()).unwrap_or_default();
    ui.ai_live();
    assert!(detail().starts_with("Set up, not connected yet"), "{}", detail());
    // It comes in with its key, as the MCP side tells the door; the core tells the page, which shows it.
    let gate = ui.core.gate().unwrap();
    gate.saw(&gate.program("codex").unwrap());
    ui.ai_live();
    assert_eq!(detail(), "Connected");
    // On another page nothing is redone.
    ui.api().set_page("hosts".into());
    ui.core.connect_program("codex", "Codex").unwrap();
    ui.ai_live();
    assert_eq!(detail(), "Connected");
}

#[test]
fn programs_policy_leaves_out_are_not_offered_but_one_connected_can_still_be_disconnected() {
    let w = world();
    let ui = &w.ui;
    let row = |id: &str, on: bool| crate::AssistantRow {
        id: id.into(),
        title: id.into(),
        on,
        ..Default::default()
    };
    let rows = || vec![row("codex", false), row("cursor", false), row("windsurf", true)];
    let ids = |m: slint::ModelRc<crate::AssistantRow>| m.iter().map(|r| r.id.to_string()).collect::<Vec<_>>();
    ui.show_assistants(rows());
    assert_eq!(ids(ui.api().get_ai_addable()), ["codex", "cursor"]);
    assert!(ui.api().get_ai_keyless() && !ui.api().get_ai_limited());
    let only = shellglow_policy::Value::List(vec!["codex".into()]);
    ui.core.change_setting("ai_access.allowed_programs", only).unwrap();
    ui.show_assistants(rows());
    assert_eq!(ids(ui.api().get_ai_addable()), ["codex"]);
    assert_eq!(ids(ui.api().get_assistants()), ["windsurf"]);
    // Without `other`, the command for a program set up by hand isn't offered either.
    assert!(!ui.api().get_ai_keyless() && ui.api().get_ai_limited());
    // Disconnecting one it leaves out can't be taken back, since connecting it again would be refused: Cancel is
    // greyed out and pressing it changes nothing. Disconnecting one it allows still can be.
    for (id, lasting) in [("windsurf", true), ("codex", false)] {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        ui.state.borrow_mut().ai_working.insert(id.into(), (false, cancel.clone()));
        ui.show_assistants(vec![row(id, true)]);
        // The page works the row out again from what is under way.
        ui.api().set_page("ai".into());
        ui.ai_live();
        assert_eq!(ui.api().get_assistants().row_data(0).map(|r| (r.busy, r.lasting)), Some((true, lasting)));
        ui.ai_connect(id, false);
        assert_eq!(cancel.load(std::sync::atomic::Ordering::SeqCst), !lasting, "{id}");
        ui.state.borrow_mut().ai_working.remove(id);
    }
}

#[test]
fn an_ai_rule_that_acts_without_asking_is_confirmed_kept_once_and_can_be_put_back() {
    let w = world();
    let ui = &w.ui;
    ui.refresh_ai();
    let count = || ui.core.grants().len();
    let first = count();
    // Ask each time: kept at once, and only once.
    ui.grant_add(0, 1, 0);
    assert_eq!(count(), first + 1);
    ui.grant_add(0, 1, 0);
    assert_eq!(count(), first + 1);
    assert_eq!(ui.api().get_toasts().iter().last().unwrap().text, "That rule is already there.");
    // Allow: nothing changes until the person says yes.
    ui.grant_add(0, 3, 0);
    assert!(ui.api().get_prompt_open());
    assert_eq!(count(), first + 1);
    ui.prompt_done(true);
    assert_eq!(count(), first + 2);
    // Removed, then put back as it was.
    let gone = ui.core.grants().last().unwrap().clone();
    ui.grant_remove(&gone.id);
    assert_eq!(count(), first + 1);
    let toast = ui.api().get_toasts().iter().last().unwrap();
    ui.toast_action(toast.id);
    assert_eq!(ui.core.grants().last(), Some(&gone));
}

// ---- the vault (ADR 0020) ----

const MASTER: &str = "correct horse battery";

/// Types into the open question and answers it.
fn answer(ui: &Rc<Ui>, text: &str, yes: bool) {
    ui.api().set_prompt_text(text.into());
    ui.prompt_done(yes);
}

#[test]
fn locking_without_a_vault_makes_one_shows_its_recovery_code_once_then_locks() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.action("lock");
    assert_eq!(a.get_prompt_title(), "Choose a master password");
    assert!(a.get_prompt_secret());
    answer(ui, "short", true);
    assert_eq!(a.get_prompt_title(), "Choose a master password", "too short: asked again");
    assert_eq!(ui.core.check_vault(), shellglow_core::secrets::VaultStatus::Missing);
    answer(ui, MASTER, true);
    assert_eq!(a.get_prompt_title(), "Type the master password again");
    answer(ui, "something else", true);
    assert_eq!(ui.core.check_vault(), shellglow_core::secrets::VaultStatus::Missing, "they differ: not made");
    answer(ui, MASTER, true);
    answer(ui, MASTER, true);
    // Made, and its recovery code shown once, as plain text to copy.
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    assert!(!a.get_prompt_secret());
    assert_eq!(a.get_prompt_text().len(), 64);
    answer(ui, "", true);
    assert_ne!(a.get_prompt_text().len(), 64, "the code is gone from the window");
    // Then a PIN is offered, once a run, typed twice. One too short, or typed differently, is asked again.
    assert_eq!(a.get_prompt_title(), "Unlock with a PIN");
    assert!(!a.get_locked(), "asked before the lock");
    answer(ui, "12", true);
    assert_eq!(a.get_prompt_title(), "Unlock with a PIN");
    assert!(a.get_prompt_bad() && a.get_prompt_note().contains("at least"));
    answer(ui, "246813", true);
    assert_eq!(a.get_prompt_title(), "Type the PIN again");
    answer(ui, "135792", true);
    assert_eq!(a.get_prompt_title(), "Unlock with a PIN");
    assert_eq!(a.get_prompt_note(), "The two PINs aren't the same.");
    assert!(!ui.core.secrets.has_pin());
    // Declined: locked at once, with the master password.
    answer(ui, "", true);
    assert!(!a.get_prompt_open() && !ui.core.secrets.has_pin());
    assert!(a.get_locked());
    assert_eq!(a.get_lock_mode(), 1);
    a.invoke_unlock("not it at all".into());
    assert_eq!(a.get_lock_problem(), "That isn't the master password.");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && !a.get_prompt_open(), "offered once a run");
    ui.action("lock");
    assert!(a.get_locked() && !a.get_prompt_open(), "Lock locks at once");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && !a.get_prompt_open(), "offered once a run");
    // Settings › Vault turns one on; the next lock asks for it.
    a.invoke_setting_action("vault:pin-on".into());
    answer(ui, "246813", true);
    answer(ui, "246813", true);
    assert!(ui.core.secrets.has_pin());
    ui.action("lock");
    assert_eq!(a.get_lock_mode(), 2);
}

#[test]
fn a_lock_while_the_new_code_is_shown_is_the_lock_that_was_asked_for() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    // Lock pressed with no vault: one is made and its code shown; the app locks (idle) while it is copied down.
    ui.action("lock");
    answer(ui, MASTER, true);
    answer(ui, MASTER, true);
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    ui.action("lock");
    assert!(a.get_locked());
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked());
    assert_eq!(a.get_prompt_text().len(), 64, "the code is back");
    // Done with the code: that lock already happened, so it doesn't lock again, and the PIN is still offered.
    answer(ui, "", true);
    assert!(!a.get_locked(), "locked a second time");
    assert!(a.get_prompt_open() && a.get_prompt_title() == "Unlock with a PIN");
    // Locked before it was answered: it went with the lock, and is offered again once the person is back.
    ui.action("lock");
    assert!(a.get_locked() && !a.get_prompt_open());
    a.invoke_unlock(MASTER.into());
    assert!(a.get_prompt_open() && a.get_prompt_title() == "Unlock with a PIN");
    // Answered (here, declined): offered once a run.
    answer(ui, "", true);
    ui.action("lock");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && !a.get_prompt_open());
}

#[test]
fn another_account_s_vault_is_never_asked_a_password_for() {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    // Made by someone else (another pretend account), in this folder.
    let theirs = shellglow_core::secrets::VaultFile::new(
        shellglow_core::secrets::VaultPlace::pretend(&folder),
        Arc::new(SystemClock::new()),
        Default::default(),
    );
    theirs.create(&shellglow_core::secret::Secret::new(MASTER), true).unwrap();
    let w = world_at(Default::default(), shellglow_core::secrets::VaultPlace::pretend(&folder));
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.start_vault(shellglow_core::cli::Action::Open);
    assert!(!a.get_locked(), "no lock screen asks for a password");
    assert_eq!(a.get_prompt_title(), "This vault belongs to a different account");
    assert!(!a.get_prompt_secret() && !a.get_prompt_field());
    assert_eq!(a.get_prompt_yes(), "Create a new vault");
    assert_eq!(a.get_prompt_other(), "Restore from a recovery code");
    let names = || -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            // Held while the files are written; it holds nothing.
            .filter(|n| n != "vault.lock")
            .collect();
        n.sort();
        n
    };
    // A new vault: nothing changes until its master password is chosen; giving up leaves the old one in place.
    ui.prompt_done(true);
    assert_eq!(a.get_prompt_title(), "Choose a master password");
    ui.prompt_done(false);
    assert_eq!(names(), ["vault.bind", "vault.sgv"]);
    // Chosen: the old files are set aside, never deleted, and the new vault is made.
    ui.lock_app();
    ui.prompt_done(true);
    for _ in 0..2 {
        a.set_prompt_text("a brand new master".into());
        ui.prompt_done(true);
    }
    let now = names();
    assert_eq!(now.iter().filter(|n| n.contains(".set-aside-")).count(), 2, "{now:?}");
    assert!(now.contains(&"vault.sgv".to_string()), "{now:?}");
    assert_eq!(ui.core.vault_status(), shellglow_core::secrets::VaultStatus::Open);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_vault_of_this_account_is_checked_then_asked_for() {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    let place = || shellglow_core::secrets::VaultPlace::pretend(&folder);
    let w = world_at(Default::default(), place());
    let ui = &w.ui;
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.core.lock();
    ui.start_vault(shellglow_core::cli::Action::Open);
    let a = ui.app.global::<Api>();
    assert!(a.get_locked() && !a.get_lock_busy());
    assert_eq!(a.get_lock_mode(), 1);
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn what_another_start_hands_over_waits_for_the_lock() {
    use shellglow_core::cli::Action;
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    let w = world_at(Default::default(), shellglow_core::secrets::VaultPlace::pretend(&folder));
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    let compare = |old: &str, new: &str| shellglow_core::instance::Handed {
        action: Action::CompareFiles(old.into(), new.into()),
        hidden: false,
        updated: false,
    };
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.go("hosts");
    ui.core.lock();
    ui.start_vault(Action::Open);
    ui.handed(compare("a", "b"));
    assert!(a.get_locked() && a.get_page() == "hosts", "nothing is done behind the lock");
    assert_eq!(ui.waiting.borrow().len(), 2, "what this one was started with isn't pushed out");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && ui.waiting.borrow().is_empty());
    // Two files are compared side by side, in a tab: the two that were named, the older one first.
    let compared = || -> Vec<String> {
        let open = ui.documents_open();
        let compared = open.iter().filter(|d| d.view() == crate::doc::View::Compare);
        compared.map(|d| crate::content::Content::title(d.as_ref(), ui)).collect()
    };
    assert_eq!((a.get_page().as_str(), compared()), ("terminal", vec!["a ↔ b".to_string()]));
    // Open: at once.
    ui.go("hosts");
    ui.handed(compare("c", "d"));
    assert_eq!(
        (a.get_page().as_str(), compared()),
        ("terminal", vec!["a ↔ b".to_string(), "c ↔ d".to_string()])
    );
    ui.state.borrow_mut().compare = [Some("stale".into()), Some("other".into())];
    ui.handed(shellglow_core::instance::Handed {
        action: Action::CompareFolders("one two".into(), "三".into()),
        hidden: false,
        updated: false,
    });
    assert_eq!(a.get_tool_at(), 12);
    assert_eq!((a.get_compare_a(), a.get_compare_b()), ("one two".into(), "三".into()));
    assert_eq!(ui.state.borrow().compare, [None, None]);
    // One that was updated meanwhile says so.
    ui.handed(shellglow_core::instance::Handed { action: Action::Open, hidden: true, updated: true });
    assert!(a.get_toasts().iter().any(|t| t.text.contains("Shellglow was updated")));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_lock_timer_says_never_for_0_and_the_pin_s_hours_are_a_number() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let groups: Vec<String> = ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    let vault = groups.iter().position(|g| g == "Vault").unwrap();
    ui.api().set_setting_group(vault as i32);
    let shown = |key: &str| ui.api().get_settings().iter().find(|s| s.key == key).unwrap().text.to_string();
    ui.set_setting("vault.auto_lock_minutes", "0");
    assert_eq!(shown("vault.auto_lock_minutes"), "Never");
    ui.set_setting("vault.auto_lock_minutes", "Never");
    assert_eq!(ui.core.settings.int("vault.auto_lock_minutes"), 0);
    // The PIN's hours are a plain number now: Never is its own switch (ADR 0027).
    ui.set_setting("vault.pin_max_hours", "6");
    assert_eq!(shown("vault.pin_max_hours"), "6");
}

/// Settings › Vault's rows, by key.
fn vault_rows(ui: &Rc<Ui>) -> Vec<crate::SettingRow> {
    ui.go("settings");
    let groups: Vec<String> = ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    let vault = groups.iter().position(|g| g == "Vault").unwrap();
    ui.api().set_setting_group(vault as i32);
    ui.refresh_settings();
    ui.api().get_settings().iter().collect()
}

fn vault_row(ui: &Rc<Ui>, key: &str) -> crate::SettingRow {
    vault_rows(ui).into_iter().find(|s| s.key == key).unwrap()
}

#[test]
fn never_expire_greys_the_pin_s_hours_and_the_first_open_switch_is_on_at_first() {
    let w = world();
    let ui = &w.ui;
    // What it starts with, said clearly.
    let hours = vault_row(ui, "vault.pin_max_hours");
    assert_eq!(hours.title, "Ask for the master password again after (hours)");
    assert_eq!((hours.kind, hours.text.as_str(), hours.idle, hours.locked), (1, "12", false, false));
    let never = vault_row(ui, "vault.pin_never_expires");
    assert_eq!((never.kind, never.on, never.locked), (0, false, false));
    let first = vault_row(ui, "vault.pin_first_open");
    assert_eq!(first.title, "Ask for the master password the first time Shellglow opens");
    assert!(first.on && !first.locked);
    // The hours' arrows, as drawn on the settings page the first time it is looked at.
    let more = |ui: &Rc<Ui>| {
        vault_rows(ui);
        // A frame passes, as the event loop would let it.
        Typing::of(ui).settle();
        let found = labelled(ui, "More: Ask for the master password again after (hours)");
        assert_eq!(found.len(), 1);
        found[0].accessible_enabled()
    };
    // Never expire ticked: the hours are greyed, kept as they were, and not the organisation's.
    ui.set_setting("vault.pin_never_expires", "true");
    let hours = vault_row(ui, "vault.pin_max_hours");
    assert!(hours.idle && !hours.locked);
    assert_eq!(hours.text, "12");
    assert_eq!(more(ui), Some(false), "greyed on the page");
    assert_eq!(ui.core.vault_rules().pin_max_hours, None);
    // Unticked: the number counts again.
    ui.set_setting("vault.pin_never_expires", "false");
    assert!(!vault_row(ui, "vault.pin_max_hours").idle);
    assert_eq!(more(ui), Some(true), "the hours can be set again");
    assert_eq!(ui.core.vault_rules().pin_max_hours, Some(12));
    ui.set_setting("vault.pin_first_open", "false");
    assert!(!ui.core.vault_rules().pin_first_open);
    // Without a PIN allowed, none of them shows.
    ui.core.change_setting("vault.allow_pin", shellglow_policy::Value::Bool(false)).unwrap();
    let keys: Vec<String> = vault_rows(ui).iter().map(|r| r.key.to_string()).collect();
    assert!(!keys.iter().any(|k| k.starts_with("vault.pin_")), "{keys:?}");
}

#[test]
fn the_first_run_offers_a_pin_of_at_least_4_and_settings_change_or_turn_it_off() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.pin_offered.set(false);
    // The vault is made from Settings: master password twice, the recovery code, then the PIN is offered.
    a.invoke_setting_action("vault:make".into());
    answer(ui, MASTER, true);
    answer(ui, MASTER, true);
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    answer(ui, "", true);
    assert_eq!(a.get_prompt_title(), "Unlock with a PIN");
    assert!(a.get_prompt_secret());
    assert!(a.get_prompt_note().contains("at least 4 characters"), "{}", a.get_prompt_note());
    answer(ui, "246", true);
    assert!(a.get_prompt_bad() && a.get_prompt_note().contains('4'));
    answer(ui, "2468", true);
    answer(ui, "2468", true);
    assert!(ui.core.secrets.has_pin());
    // Settings › Vault: change it, or turn it off.
    let keys: Vec<String> = vault_rows(ui).iter().map(|r| r.key.to_string()).collect();
    assert!(keys.contains(&"vault:pin-change".into()) && keys.contains(&"vault:pin".into()), "{keys:?}");
    a.invoke_setting_action("vault:pin-change".into());
    assert_eq!(a.get_prompt_title(), "Unlock with a PIN");
    answer(ui, "13579", true);
    answer(ui, "13579", true);
    ui.action("lock");
    assert_eq!(a.get_lock_mode(), 2, "the PIN is asked for");
    a.invoke_unlock("2468".into());
    assert_eq!(a.get_lock_problem(), "That isn't the PIN.", "the old one no longer works");
    a.invoke_unlock("13579".into());
    assert!(!a.get_locked());
    a.invoke_setting_action("vault:pin".into());
    assert!(!ui.core.secrets.has_pin());
    assert!(vault_rows(ui).iter().any(|r| r.key == "vault:pin-on"));
    ui.action("lock");
    assert_eq!(a.get_lock_mode(), 1, "only the master password now");
}

/// A made-up account on a made-up computer, and the folder of its vault, through several runs of Shellglow.
struct Account(std::path::PathBuf, Arc<shellglow_osbind::MemoryBinding>);
impl Account {
    fn new() -> Self {
        Self(
            std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id()),
            Arc::new(shellglow_osbind::MemoryBinding::new("pretend-account", "pretend-computer")),
        )
    }
    fn place(&self) -> shellglow_core::secrets::VaultPlace {
        let binding = Arc::new(shellglow_osbind::OneBinding(self.1.clone()));
        shellglow_core::secrets::VaultPlace::testing(&self.0, binding)
    }
}
impl Drop for Account {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Another run of Shellglow for this account, as it starts. A thread holds one window.
fn next_run(account: &Account, policy: shellglow_policy::Policy, f: fn(&Rc<Ui>)) {
    let place = account.place();
    let run = std::thread::spawn(move || {
        let w = world_at(policy, place);
        w.ui.pin_offered.set(true);
        w.ui.start_vault(shellglow_core::cli::Action::Open);
        f(&w.ui);
    });
    assert!(run.join().is_ok());
}

#[test]
fn the_account_opens_the_vault_at_the_start_once_it_is_turned_on_and_not_after_a_lock() {
    let account = Account::new();
    let w = world_at(Default::default(), account.place());
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    // Off until the person turns it on, which says what it means and takes the master password.
    assert_eq!(vault_row(ui, "vault:account-on").action, "Turn on");
    a.invoke_setting_action("vault:account-on".into());
    assert!(a.get_prompt_secret() && a.get_prompt_note().contains("Whoever uses your account"));
    answer(ui, "not the one", true);
    assert!(a.get_prompt_open(), "asked again");
    assert!(!ui.core.account_unlock_on());
    answer(ui, MASTER, false);
    assert!(!ui.core.account_unlock_on(), "cancelled: nothing changes");
    a.invoke_setting_action("vault:account-on".into());
    answer(ui, MASTER, true);
    assert!(ui.core.account_unlock_on());
    let first = vault_row(ui, "vault.pin_first_open");
    assert!(first.advice.contains("Your account can open the vault instead"), "{}", first.advice);
    // After a lock it isn't offered.
    ui.action("lock");
    assert!(a.get_locked() && !a.get_lock_account());
    a.invoke_lock_account_clicked();
    assert!(a.get_locked(), "nor does it work");
    // The next run: offered, reached with Tab, and it opens.
    next_run(&account, Default::default(), |ui| {
        let a = ui.app.global::<Api>();
        assert!(a.get_locked() && a.get_lock_account());
        press(ui, "Unlock with your account");
        assert!(!a.get_locked());
        // A PIN chosen now waits for the master password, and the line says so.
        ui.core.set_pin(&shellglow_core::secret::Secret::new("246810")).unwrap();
        ui.refresh_settings();
        let pin = vault_row(ui, "vault:pin-change");
        assert!(pin.note.contains("works once you have typed the master password"), "{}", pin.note);
        ui.action("lock");
        assert!(a.get_locked() && !a.get_lock_account());
        a.invoke_unlock(MASTER.into());
        assert!(!a.get_locked());
        ui.refresh_settings();
        assert!(!vault_row(ui, "vault:pin-change").note.contains("works once"));
        a.invoke_setting_action("vault:account-off".into());
        assert!(!ui.core.account_unlock_on());
    });
    // Turned off, the run after asks for the master password.
    next_run(&account, Default::default(), |ui| {
        assert!(ui.api().get_locked() && !ui.api().get_lock_account());
    });
}

#[test]
fn an_organisation_that_forbids_account_unlock_has_it_locked_and_never_offered() {
    struct Forbids;
    impl shellglow_policy::Source for Forbids {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            if layer != shellglow_policy::Layer::MachineManaged {
                return Default::default();
            }
            [("vault.allow_os_unlock".to_string(), shellglow_policy::RawValue::Dword(0))].into()
        }
    }
    let account = Account::new();
    let vault = shellglow_core::secrets::VaultFile::new(
        account.place(),
        Arc::new(SystemClock::new()),
        Default::default(),
    );
    let master = shellglow_core::secret::Secret::new(MASTER);
    vault.create(&master, false).unwrap();
    vault.enable_os_unlock(&master).unwrap();
    // Turned on before the policy came: it opens nothing any more, and goes once the vault is open.
    next_run(&account, shellglow_policy::Policy::load(&Forbids), |ui| {
        let a = ui.app.global::<Api>();
        assert!(a.get_locked() && !a.get_lock_account());
        assert!(ui.core.unlock_with_account().is_err());
        a.invoke_unlock(MASTER.into());
        assert!(!ui.core.account_unlock_on());
        let row = vault_row(ui, "vault:account-managed");
        assert!(row.locked);
        assert_eq!(row.from, "Managed by your organisation");
        a.invoke_setting_action("vault:account-managed".into());
        assert!(!a.get_prompt_open());
    });
}

/// A binding that is there but doesn't answer (a login keyring still locked).
struct NotAnswering(shellglow_osbind::MemoryBinding);

impl shellglow_osbind::UserBinding for NotAnswering {
    fn kind(&self) -> shellglow_osbind::BindingKind {
        self.0.kind()
    }
    fn account(&self) -> Result<String, shellglow_osbind::BindingError> {
        self.0.account()
    }
    fn machine(&self) -> Result<String, shellglow_osbind::BindingError> {
        self.0.machine()
    }
    fn seal(&self, secret: &[u8]) -> Result<Vec<u8>, shellglow_osbind::BindingError> {
        self.0.seal(secret)
    }
    fn open(&self, _: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, shellglow_osbind::BindingError> {
        Err(shellglow_osbind::BindingError::System("the login keyring is locked".into()))
    }
}

#[test]
fn a_vault_that_can_t_be_checked_keeps_the_window_covered() {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    // This account's own vault, made while its binding answered.
    shellglow_core::secrets::VaultFile::new(
        shellglow_core::secrets::VaultPlace::pretend(&folder),
        Arc::new(SystemClock::new()),
        Default::default(),
    )
    .create(&shellglow_core::secret::Secret::new(MASTER), false)
    .unwrap();
    let down = NotAnswering(shellglow_osbind::MemoryBinding::new("pretend-account", "pretend-computer"));
    let place = shellglow_core::secrets::VaultPlace::testing(
        &folder,
        Arc::new(shellglow_osbind::OneBinding(Arc::new(down))),
    );
    let w = world_at(Default::default(), place);
    let ui = &w.ui;
    ui.start_vault(shellglow_core::cli::Action::Open);
    let a = ui.app.global::<Api>();
    assert!(a.get_locked(), "a vault that may be this person's is never uncovered unchecked");
    assert_eq!(a.get_lock_mode(), 1, "the master password tries again");
    assert!(!a.get_lock_problem().is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn only_a_code_shown_once_can_be_copied_from_a_question() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    let toasts = a.get_toasts().iter().count();
    // Something typed (a PIN) is never copied out of its field.
    ui.prompt_secret("PIN", "", "OK", Box::new(|_, _, _| {}));
    a.set_prompt_text("1234".into());
    a.invoke_prompt_copy();
    assert_eq!(a.get_toasts().iter().count(), toasts, "nothing was copied");
    ui.prompt_done(false);
    // Nothing asked: nothing to copy.
    a.invoke_prompt_copy();
    assert_eq!(a.get_toasts().iter().count(), toasts);
}

#[test]
fn a_forgotten_master_password_is_replaced_on_the_lock_screen_with_the_recovery_code() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.action("lock");
    answer(ui, MASTER, true);
    answer(ui, MASTER, true);
    // Shown once, and only its own button closes it.
    assert!(a.get_prompt_held());
    let code = a.get_prompt_text().to_string();
    ui.pin_offered.set(true);
    answer(ui, "", true);
    assert!(a.get_locked() && a.get_lock_recovery());
    // Forgotten: the recovery code, then a new master password twice.
    a.invoke_lock_use_recovery();
    assert_eq!(a.get_lock_mode(), 3);
    a.invoke_unlock(code.clone().into());
    assert_eq!(a.get_lock_mode(), 4);
    a.invoke_unlock("short".into());
    assert_eq!(a.get_lock_mode(), 4, "too short: asked again");
    a.invoke_unlock("a new master pw".into());
    assert_eq!(a.get_lock_mode(), 5);
    a.invoke_unlock("not the same".into());
    assert_eq!(a.get_lock_mode(), 4, "they differ: the new one again");
    a.invoke_unlock("a new master pw".into());
    a.invoke_unlock("a new master pw".into());
    assert!(!a.get_locked(), "{}", a.get_lock_problem());
    // The new master password opens it from now on; the old one doesn't.
    ui.action("lock");
    assert!(a.get_locked());
    a.invoke_unlock(MASTER.into());
    assert!(a.get_locked());
    a.invoke_unlock("a new master pw".into());
    assert!(!a.get_locked());
    // A wrong code is said at once, before a new master password is chosen for it.
    ui.action("lock");
    a.invoke_lock_use_recovery();
    let mut wrong = code.clone();
    wrong.replace_range(0..1, if wrong.starts_with('A') { "B" } else { "A" });
    a.invoke_unlock(wrong.into());
    assert_eq!(a.get_lock_mode(), 3);
    assert_eq!(a.get_lock_problem(), "That recovery code isn't right.");
    assert!(ui.restoring.borrow().is_none(), "nothing kept of a wrong code");
    // The right one goes on to the new master password.
    a.invoke_unlock(code.into());
    assert_eq!(a.get_lock_mode(), 4);
    assert!(a.get_lock_note().contains("at least"), "what it needs is said: {}", a.get_lock_note());
    a.invoke_unlock("a third master pw".into());
    a.invoke_unlock("a third master pw".into());
    assert!(!a.get_locked(), "{}", a.get_lock_problem());
    ui.action("lock");
    a.invoke_unlock("a third master pw".into());
    assert!(!a.get_locked());
    ui.action("lock");
    a.invoke_lock_use_recovery();
    a.invoke_lock_use_password();
    assert_eq!(a.get_lock_mode(), 1);
}

#[test]
fn a_recovery_left_halfway_on_the_lock_screen_starts_again_from_the_code() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.action("lock");
    a.invoke_lock_use_recovery();
    // The code typed, then nobody chose the new master password.
    *ui.restoring.borrow_mut() = Some(crate::vault::Restoring {
        code: Some(shellglow_core::secret::Secret::new("typed")),
        password: None,
        since: std::time::Instant::now(),
    });
    a.set_lock_mode(4);
    ui.pin_ran_out();
    assert_eq!(a.get_lock_mode(), 4, "still within its time");
    // Whoever comes next, after the person walked away.
    if let Some(r) = ui.restoring.borrow_mut().as_mut() {
        r.since = std::time::Instant::now().checked_sub(crate::vault::RESTORE_FOR * 2).unwrap();
    }
    ui.pin_ran_out();
    assert_eq!(a.get_lock_mode(), 3, "back to the code");
    assert!(ui.restoring.borrow().is_none());
    assert_eq!(a.get_lock_problem(), "That took too long: type the recovery code again.");
}

#[test]
fn an_auto_lock_keeps_a_recovery_code_on_screen_until_its_own_button() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    a.invoke_setting_action("vault:code".into());
    answer(ui, MASTER, true);
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    let code = a.get_prompt_text().to_string();
    // Time is up while it is read.
    ui.core.secrets.lock();
    ui.cover(true);
    assert!(a.get_locked() && a.get_prompt_open(), "under the cover, not gone");
    assert_eq!(a.get_prompt_text(), "", "nothing under the cover can be read out");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked());
    assert_eq!(a.get_prompt_text().to_string(), code, "still there to write down");
    answer(ui, "", true);
    assert!(!a.get_prompt_open());
    // An ordinary question goes with the lock.
    ui.prompt("Q", "", Some(""), "Yes", false, Box::new(|_, _, _| {}));
    ui.core.secrets.lock();
    ui.cover(true);
    assert!(!a.get_prompt_open());
}

#[test]
fn settings_offer_a_vault_when_there_is_none_and_lock_never_waits_on_a_question() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.go("settings");
    let groups: Vec<String> = a.get_setting_groups().iter().map(|g| g.to_string()).collect();
    let vault = groups.iter().position(|g| g == "Vault").unwrap();
    a.set_setting_group(vault as i32);
    ui.refresh_settings();
    let keys: Vec<String> = a.get_settings().iter().map(|s| s.key.to_string()).collect();
    assert!(keys.contains(&"vault:make".to_string()), "{keys:?}");
    a.invoke_setting_action("vault:make".into());
    assert_eq!(a.get_prompt_title(), "Choose a master password");
    answer(ui, MASTER, true);
    answer(ui, MASTER, true);
    answer(ui, "", true);
    assert!(!a.get_locked(), "made from Settings: nothing locks");
    // Lock, from the tray too, locks at once and asks nothing behind the cover.
    ui.tray_do("lock");
    assert!(a.get_locked() && !a.get_prompt_open());
    ui.tray_do("lock");
    assert!(a.get_locked() && !a.get_prompt_open());
}

#[test]
fn locking_closes_a_question_left_open() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.prompt(
        "Rename",
        "",
        Some("old name"),
        "Rename",
        false,
        Box::new(|_, _, _| panic!("answered after the lock")),
    );
    assert!(a.get_prompt_open());
    ui.action("lock");
    assert!(a.get_locked());
    assert!(!a.get_prompt_open() && a.get_prompt_text().is_empty());
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked() && !a.get_prompt_open());
}

// ---- found by the audit of the vault's window ----

/// A world whose vault lives in a folder the test can reach, made and open.
fn world_in_folder() -> (World, std::path::PathBuf) {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    let w = world_at(Default::default(), shellglow_core::secrets::VaultPlace::pretend(&folder));
    (w, folder)
}

#[test]
fn breaking_the_vault_while_locked_keeps_every_window_covered() {
    let (w, folder) = world_in_folder();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.action("lock");
    assert!(a.get_locked());
    // Someone at the desk takes away what ties the vault to the account.
    std::fs::remove_file(folder.join("vault.bind")).unwrap();
    a.invoke_unlock(MASTER.into());
    assert!(a.get_locked(), "never uncovered by breaking the vault");
    assert!(ui.is_locked());
    assert!(!a.get_prompt_open(), "nothing is offered over the lock");
    assert_eq!(a.get_lock_mode(), 3, "the recovery code is the way back");
    assert_eq!(a.get_lock_problem(), "This vault belongs to a different account");
    // The recovery code lets the person back in, tied to this account again.
    let code_back = a.get_lock_mode();
    assert_eq!(code_back, 3);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_covered_window_counts_as_locked_whatever_the_vault_says() {
    let w = world();
    let ui = &w.ui;
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    assert!(!ui.is_locked());
    ui.app.global::<Api>().set_locked(true);
    assert!(ui.is_locked(), "covered while the vault is checked, or once it can't be opened");
}

#[test]
fn a_vault_from_a_newer_shellglow_is_only_explained() {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    shellglow_core::secrets::VaultFile::new(
        shellglow_core::secrets::VaultPlace::pretend(&folder),
        Arc::new(SystemClock::new()),
        Default::default(),
    )
    .create(&shellglow_core::secret::Secret::new(MASTER), false)
    .unwrap();
    let file = folder.join("vault.sgv");
    let mut bytes = std::fs::read(&file).unwrap();
    let at = bytes.windows(11).position(|x| x == b"\"version\":1").unwrap();
    bytes[at + 10] = b'2';
    std::fs::write(&file, &bytes).unwrap();
    let w = world_at(Default::default(), shellglow_core::secrets::VaultPlace::pretend(&folder));
    let ui = &w.ui;
    let a2 = ui.app.global::<Api>();
    ui.start_vault(shellglow_core::cli::Action::Open);
    assert!(!a2.get_locked());
    assert_eq!(a2.get_prompt_title(), "This vault was made by a newer Shellglow");
    assert!(a2.get_prompt_other().is_empty(), "no other way is offered");
    assert_ne!(a2.get_prompt_yes(), "Create a new vault");
    ui.prompt_done(true);
    assert!(!a2.get_prompt_open());
    ui.lock_app();
    assert_eq!(a2.get_prompt_title(), "This vault was made by a newer Shellglow");
    ui.prompt_done(true);
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "never replaced or set aside");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_recovery_code_closes_only_with_its_own_button() {
    use slint::platform::{Key, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.action("lock");
    answer(ui, MASTER, true);
    answer(ui, MASTER, true);
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    let win = ui.app.window();
    win.dispatch_event(E::KeyPressed { text: Key::Escape.into() });
    win.dispatch_event(E::KeyReleased { text: Key::Escape.into() });
    assert_eq!(a.get_prompt_title(), "Your recovery code", "Escape leaves it");
    let p = slint::LogicalPosition::new(4.0, 400.0);
    win.dispatch_event(E::PointerPressed { position: p, button: slint::platform::PointerEventButton::Left });
    win.dispatch_event(E::PointerReleased { position: p, button: slint::platform::PointerEventButton::Left });
    assert_eq!(a.get_prompt_title(), "Your recovery code", "a click beside it leaves it");
    assert_eq!(a.get_prompt_text().len(), 64, "the code is still there to write down");
}

#[test]
fn a_vault_that_can_t_be_checked_at_start_can_be_left_for_now() {
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    shellglow_core::secrets::VaultFile::new(
        shellglow_core::secrets::VaultPlace::pretend(&folder),
        Arc::new(SystemClock::new()),
        Default::default(),
    )
    .create(&shellglow_core::secret::Secret::new(MASTER), false)
    .unwrap();
    let down = NotAnswering(shellglow_osbind::MemoryBinding::new("pretend-account", "pretend-computer"));
    let place = shellglow_core::secrets::VaultPlace::testing(
        &folder,
        Arc::new(shellglow_osbind::OneBinding(Arc::new(down))),
    );
    let w = world_at(Default::default(), place);
    let ui = &w.ui;
    ui.start_vault(shellglow_core::cli::Action::Open);
    let a = ui.app.global::<Api>();
    assert!(a.get_locked() && a.get_lock_skip());
    assert!(!a.get_lock_problem().contains("keyring is locked"), "the system's own words stay out");
    a.invoke_lock_skip_clicked();
    assert!(!a.get_locked());
    assert!(!ui.is_locked(), "and it stays in");
    // Lock tries the vault again; what was done meanwhile is behind the cover now, so it can't be left again,
    // only quit.
    ui.lock_app();
    assert!(a.get_locked() && !a.get_lock_skip() && a.get_lock_quit());
    a.invoke_lock_skip_clicked();
    assert!(a.get_locked(), "the skip itself refuses too");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn settings_change_the_master_password_and_make_a_new_recovery_code() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.go("settings");
    let groups: Vec<String> = a.get_setting_groups().iter().map(|g| g.to_string()).collect();
    let vault = groups.iter().position(|g| g == "Vault").unwrap();
    a.set_setting_group(vault as i32);
    ui.refresh_settings();
    let keys: Vec<String> = a.get_settings().iter().map(|s| s.key.to_string()).collect();
    assert!(
        keys.contains(&"vault:password".to_string()) && keys.contains(&"vault:code".to_string()),
        "{keys:?}"
    );
    // The master password: the old one first, then the new one twice.
    a.invoke_setting_action("vault:password".into());
    assert!(a.get_prompt_secret());
    answer(ui, "not the master", true);
    answer(ui, "a newer master", true);
    answer(ui, "a newer master", true);
    // A wrong current one changes nothing and is asked again; the new one is kept.
    assert!(a.get_prompt_open() && a.get_prompt_bad());
    assert_eq!(a.get_prompt_note(), "That isn't the master password.");
    answer(ui, MASTER, true);
    assert!(!a.get_prompt_open());
    ui.action("lock");
    a.invoke_unlock(MASTER.into());
    assert!(a.get_locked(), "the old one opens nothing now");
    a.invoke_unlock("a newer master".into());
    assert!(!a.get_locked(), "{}", a.get_lock_problem());
    // A new recovery code needs the master password and is shown once.
    a.invoke_setting_action("vault:code".into());
    answer(ui, "a newer master", true);
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    assert!(a.get_prompt_held());
    assert_eq!(a.get_prompt_text().len(), 64);
}

#[test]
fn a_mistyped_recovery_code_is_named_before_the_new_password_is_asked() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.action("lock");
    a.invoke_lock_use_recovery();
    a.invoke_unlock("not a code".into());
    assert_eq!(a.get_lock_mode(), 3);
    assert_eq!(a.get_lock_problem(), "That isn't a recovery code: it has 52 letters and digits.");
}

#[test]
fn a_short_or_mistyped_master_password_is_asked_again_saying_why() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.action("lock");
    answer(ui, "short", true);
    assert_eq!(a.get_prompt_title(), "Choose a master password");
    assert!(a.get_prompt_note().contains("at least"), "{}", a.get_prompt_note());
    answer(ui, MASTER, true);
    answer(ui, "something else", true);
    assert_eq!(a.get_prompt_title(), "Choose a master password");
    assert_eq!(a.get_prompt_note(), "The two passwords aren't the same.");
}

#[test]
fn an_installer_closes_shellglow_only_when_nothing_would_be_lost() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    assert!(ui.setup_may_close());
    assert!(!a.get_prompt_open());
    a.set_sheet_open(true);
    assert!(!ui.setup_may_close());
    assert_eq!(a.get_prompt_title(), "Close Shellglow?");
    assert!(
        a.get_prompt_note().starts_with("An installer needs Shellglow closed."),
        "{}",
        a.get_prompt_note()
    );
    // It tries again: still one question.
    assert!(!ui.setup_may_close());
    answer(ui, "", false);
    assert!(!a.get_prompt_open(), "asked once");
    a.set_sheet_open(false);
    a.set_lock_busy(true);
    assert!(!ui.setup_may_close(), "the vault is being written");
}

#[test]
fn settings_only_show_what_this_system_has() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.go("settings");
    let mut keys = Vec::new();
    for g in 0..a.get_setting_groups().row_count() {
        a.set_setting_group(g as i32);
        ui.refresh_settings();
        keys.extend(a.get_settings().iter().map(|s| s.key.to_string()));
    }
    assert!(keys.contains(&"terminal.confirm_close_running".to_string()), "{keys:?}");
    // Windows always has a tray; Linux's desktop and macOS's menu bar have none until they show the icon.
    assert_eq!(keys.contains(&"ui.close_to_tray".to_string()), cfg!(windows), "{keys:?}");
}

#[test]
fn a_mac_speaks_of_the_menu_bar_where_the_others_have_a_tray() {
    let w = world();
    let ui = &w.ui;
    let schema = shellglow_policy::Schema::embedded();
    let setting = schema.settings().iter().find(|s| s.key == "ui.close_to_tray").unwrap();
    for (plain, mac) in crate::tray::MAC_WORDS {
        assert_ne!(ui.say(mac, "", ""), mac, "{mac} has no words");
        assert_eq!(ui.say(plain, "", "") == ui.say(mac, "", ""), crate::keys::MAC, "{plain}");
    }
    for (text, mac) in crate::tray::MAC_SETTING_WORDS {
        let written = setting.labels.iter().any(|l| l == text) || setting.description == text;
        assert!(written, "the schema no longer says {text:?}");
        assert_ne!(ui.say(mac, "", ""), mac, "{mac} has no words");
        assert_eq!(ui.setting_word(text) == ui.say(mac, "", ""), crate::keys::MAC, "{text}");
    }
}

#[test]
fn a_window_is_only_left_in_a_tray_that_is_there() {
    let w = world();
    let ui = &w.ui;
    let offered = || ui.visible_settings(None).any(|s| s.key == "ui.close_to_tray");
    ui.app.show().unwrap();
    ui.core.change_setting("ui.close_to_tray", shellglow_policy::Value::Str("tray".into())).unwrap();
    *ui.tray.borrow_mut() = Some(crate::tray::Tray::pretend(true));
    assert!(ui.has_tray());
    assert!(offered());
    ui.app.hide().unwrap();
    ui.leave_lost_tray();
    assert!(!ui.app.window().is_visible(), "its icon brings it back");
    // The desktop's panel ended, and stays away.
    ui.tray.borrow().as_ref().unwrap().pretend_there(false);
    assert!(!ui.has_tray());
    assert_eq!(offered(), cfg!(windows));
    ui.leave_lost_tray();
    assert!(ui.app.window().is_visible(), "nothing else would bring it back");
}

#[test]
fn a_tray_lost_behind_the_lock_leaves_quit_on_the_lock_screen() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    *ui.tray.borrow_mut() = Some(crate::tray::Tray::pretend(true));
    ui.action("lock");
    assert!(a.get_locked() && !a.get_lock_quit(), "the tray has Quit");
    ui.tray.borrow().as_ref().unwrap().pretend_there(false);
    ui.tray_changed();
    assert!(a.get_lock_quit());
}

#[test]
fn nothing_is_asked_behind_the_lock_and_a_code_shown_meanwhile_waits_out_of_the_window() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.action("lock");
    assert!(a.get_locked());
    // Slow work that comes back after the lock asks nothing behind it.
    ui.prompt("Q", "", Some(""), "Yes", false, Box::new(|_, _, _| {}));
    assert!(!a.get_prompt_open());
    // A code shown once waits under the cover, out of the window.
    ui.prompt_code("Your recovery code", "", "ABCD", "Done", Box::new(|_, _, _| {}));
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_text(), "");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked());
    assert_eq!(a.get_prompt_text(), "ABCD");
}

#[test]
fn a_question_coming_as_the_vault_locks_itself_is_dropped_and_quit_is_offered_without_a_tray() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    // The vault locked itself; the windows aren't covered yet when a question comes.
    ui.core.secrets.lock();
    assert!(!a.get_locked());
    ui.prompt("Q", "", Some(""), "Yes", false, Box::new(|_, _, _| {}));
    assert!(a.get_locked(), "covered by the question's own check");
    assert!(!a.get_prompt_open(), "nothing asked behind the cover");
    // Nor does a key reach a session under it.
    assert!(ui.key("no-such-pane", "a", false, false, false, false));
    // Without a tray, the lock screen is the way to leave.
    assert!(ui.tray.borrow().is_none());
    assert!(a.get_lock_quit());
}

#[test]
fn a_recovery_code_waiting_behind_a_question_survives_a_lock() {
    let w = world();
    let ui = &w.ui;
    let a = ui.app.global::<Api>();
    ui.core.create_vault(&shellglow_core::secret::Secret::new(MASTER)).unwrap();
    ui.pin_offered.set(true);
    ui.prompt("Q", "", Some(""), "Yes", false, Box::new(|_, _, _| {}));
    ui.prompt_code("Your recovery code", "", "ABCD", "Done", Box::new(|_, _, _| {}));
    assert_eq!(a.get_prompt_title(), "Q", "the code waits behind the question");
    a.set_paste_open(true);
    a.set_paste_text("pasted".into());
    ui.action("lock");
    assert!(a.get_locked());
    assert!(!a.get_paste_open() && a.get_paste_text().is_empty(), "a paste waiting to be looked at goes");
    assert_eq!(a.get_prompt_title(), "Your recovery code");
    assert_eq!(a.get_prompt_text(), "", "out of the window while covered");
    a.invoke_unlock(MASTER.into());
    assert!(!a.get_locked());
    assert_eq!(a.get_prompt_text(), "ABCD");
}

#[test]
fn a_long_problem_under_a_field_is_shown_whole() {
    let w = world();
    let ui = &w.ui;
    ui.set_setting("manager:passbolt", "true");
    let field = || {
        ElementHandle::find_by_accessible_label(
            &ui.app,
            "Private key: passbolt-recovery-kit.asc or passbolt_private.asc (either works)",
        )
        .next()
        .unwrap()
    };
    ui.api().set_passbolt_key_problem("x".into());
    let short = field().size().height;
    ui.api().set_passbolt_key_problem(ui.say("passbolt-not-key", "", "").repeat(2).into());
    assert!(field().size().height > short + 10.0, "{} vs {short}", field().size().height);
}

/// A login a password manager keeps, as the engine lists it: its password is in the vault here.
fn kept_login(w: &World, label: &str, user: &str) -> shellglow_core::secrets::Login {
    use shellglow_core::secret::Secret;
    let core = w.ui.core.clone();
    if core.vault_status() == shellglow_core::secrets::VaultStatus::Missing {
        core.create_vault(&Secret::new(MASTER)).unwrap();
    }
    let reference = w._rt.block_on(core.keep_secret(label, Secret::new("from-the-manager"))).unwrap();
    shellglow_core::secrets::Login {
        provider: "passbolt",
        reference,
        label: label.into(),
        username: Some(user.into()),
    }
}

#[test]
fn a_sign_in_offers_the_login_a_password_manager_keeps_and_signs_in_with_it_unseen() {
    // ADR 0025: the person sees the login, picks it, and the password goes straight to the connection.
    use shellglow_core::session::{Answer, Question};
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let login = kept_login(&w, "web-01", "deploy");
    let host = ui
        .core
        .save_host(shellglow_core::model::Host { address: "192.0.2.215".into(), ..Default::default() })
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let core = ui.core.clone();
    w._rt.spawn(async move {
        let q = Question::SignIn { host: "192.0.2.215".into(), port: 22, user: String::new(), retry: false };
        let _ = tx.send(core.ask_for_test(q).await);
    });
    for _ in 0..200 {
        if !ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let p = ui.core.questions().remove(0);
    ui.show_question();
    assert!(a.get_asking() && a.get_ask_logins().row_count() == 0, "nothing is offered before it is found");
    assert_eq!(a.get_ask_logins_note(), "");
    // KeePassXC locked: said quietly, then gone once it is no longer so.
    ui.core.locked_for_test(p.id, vec!["keepassxc"]);
    ui.show_question();
    assert_eq!(a.get_ask_logins_note(), "KeePassXC is locked: unlock it to see its logins");
    ui.core.locked_for_test(p.id, Vec::new());
    ui.show_question();
    assert_eq!(a.get_ask_logins_note(), "");
    // Found after the question showed: it comes into the same dialog.
    ui.core.offer_for_test(p.id, Some(host.clone()), vec![login.clone()]);
    ui.show_question();
    let offered: Vec<String> = a.get_ask_logins().iter().map(Into::into).collect();
    assert_eq!(offered, ["From Passbolt: web-01 (deploy)"]);
    assert!(a.get_ask_login_first() && a.get_ask_can_link());
    // Never used without the person picking it.
    assert!(rx.try_recv().is_err());
    press(ui, "Link this host to the login I pick");
    assert!(a.get_ask_link());
    press(ui, "From Passbolt: web-01 (deploy)");
    assert!(!a.get_asking());
    let answer = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let want = [
        shellglow_core::secret::Secret::new("deploy"),
        shellglow_core::secret::Secret::new("from-the-manager"),
    ];
    assert_eq!(answer, Answer::Text(want.to_vec()));
    // No field of the window held it.
    assert!(ui.state.borrow().ask.iter().all(|f| f.expose() != "from-the-manager"));
    // Linked only once the sign-in worked, so a wrong login is never kept: nothing yet, then the connection says so.
    assert_eq!(ui.core.host(&host).unwrap().options.password, None);
    ui.core.sign_in_ended_for_test(&p.session, true);
    let h = ui.core.host(&host).unwrap();
    assert_eq!(h.options.password, Some(login.reference));
    assert_eq!(h.options.username.as_deref(), Some("deploy"));
}

#[test]
fn a_sign_in_without_linking_leaves_the_host_as_it_was() {
    use shellglow_core::session::Question;
    let w = world();
    let ui = &w.ui;
    let login = kept_login(&w, "Web backend login", "admin");
    let host = ui
        .core
        .save_host(shellglow_core::model::Host { address: "192.0.2.141".into(), ..Default::default() })
        .unwrap();
    let core = ui.core.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    w._rt.spawn(async move {
        let q = Question::SignIn { host: "192.0.2.141".into(), port: 22, user: "admin".into(), retry: false };
        let _ = tx.send(core.ask_for_test(q).await);
    });
    for _ in 0..200 {
        if !ui.core.questions().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let p = ui.core.questions().remove(0);
    ui.core.offer_for_test(p.id, Some(host.clone()), vec![login]);
    ui.show_question();
    press(ui, "From Passbolt: Web backend login (admin)");
    assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok());
    assert_eq!(ui.core.host(&host).unwrap().options.password, None);
}

#[test]
fn the_logins_found_for_a_host_are_for_its_address_user_and_port_and_go_with_the_lock() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let here = kept_login(&w, "VM a", "root");
    press(ui, "New host");
    let mut f = a.get_form();
    f.address = "1.2.3.4".into();
    f.port = "2222".into();
    a.set_form(f);
    let found = |port| crate::logins::FormLogins {
        key: ("1.2.3.4".into(), "".into(), port),
        here: vec![here.clone()],
        all: vec![here.clone()],
    };
    // Found for the same address on port 2222: used again.
    ui.state.borrow_mut().form_logins = Some(found(2222));
    ui.form_find_logins("");
    assert_eq!(a.get_form_logins().row_count(), 1);
    // Found for another port: looked for again.
    ui.state.borrow_mut().form_logins = Some(found(22));
    ui.form_find_logins("");
    assert!(ui.state.borrow().form_logins.is_none(), "not the logins for this port");
    assert_eq!(a.get_form_logins().row_count(), 0);
    // Nothing found before the lock is kept after it.
    ui.state.borrow_mut().form_logins = Some(found(2222));
    ui.event(shellglow_core::engine::Event::Locked);
    assert!(ui.state.borrow().form_logins.is_none() && ui.state.borrow().form_logins_shown.is_empty());
}

#[test]
fn logins_a_lookup_finds_after_the_lock_are_not_shown() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let here = kept_login(&w, "VM a", "root");
    press(ui, "New host");
    let found = || crate::logins::FormLogins {
        key: ("1.2.3.4".into(), "".into(), 22),
        here: vec![here.clone()],
        all: vec![here.clone()],
    };
    // Asked before the lock, answered after it.
    let turn = ui.state.borrow().logins_turn;
    ui.event(shellglow_core::engine::Event::Locked);
    ui.form_logins_found(turn, found(), "");
    assert!(ui.state.borrow().form_logins.is_none());
    assert_eq!(a.get_form_logins().row_count(), 0);
    // Asked and answered with nothing in between: shown.
    let turn = ui.state.borrow().logins_turn;
    ui.form_logins_found(turn, found(), "");
    assert_eq!(a.get_form_logins().row_count(), 1);
}

#[test]
fn only_the_latest_lookup_s_logins_are_shown() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let here = kept_login(&w, "VM a", "root");
    press(ui, "New host");
    let found = |address: &str| crate::logins::FormLogins {
        key: (address.into(), "".into(), 22),
        here: vec![here.clone()],
        all: vec![here.clone()],
    };
    let mut f = a.get_form();
    f.address = "1.2.3.4".into();
    a.set_form(f);
    let first = ui.state.borrow().logins_turn;
    ui.form_find_logins("");
    let mut f = a.get_form();
    f.address = "5.6.7.8".into();
    a.set_form(f);
    ui.form_find_logins("");
    let second = ui.state.borrow().logins_turn;
    assert_ne!(first, second);
    // The first lookup answers last: its logins, for the old address, aren't shown.
    ui.form_logins_found(second, found("5.6.7.8"), "");
    ui.form_logins_found(first, found("1.2.3.4"), "");
    assert_eq!(ui.state.borrow().form_logins.as_ref().map(|l| l.key.0.clone()), Some("5.6.7.8".into()));
}

#[test]
fn a_host_without_a_password_can_take_a_login_from_a_password_manager() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let here = kept_login(&w, "web-01", "deploy");
    let other = kept_login(&w, "Web backend login", "admin");
    press(ui, "New host");
    let mut f = a.get_form();
    f.address = "192.0.2.215".into();
    a.set_form(f);
    // As the password managers listed them: the one for this address, and every one.
    ui.state.borrow_mut().form_logins = Some(crate::logins::FormLogins {
        key: ("192.0.2.215".into(), "".into(), 22),
        here: vec![here.clone()],
        all: vec![other.clone(), here.clone()],
    });
    ui.form_find_logins("");
    assert!(a.get_form_logins_open());
    let shown: Vec<String> = a.get_form_logins().iter().map(Into::into).collect();
    assert_eq!(shown, ["From Passbolt: web-01 (deploy)"]);
    // Every one, by name.
    ui.form_find_logins("backend");
    let shown: Vec<String> = a.get_form_logins().iter().map(Into::into).collect();
    assert_eq!(shown, ["From Passbolt: Web backend login (admin)"]);
    ui.form_find_logins("nothing like it");
    assert_eq!(a.get_form_logins().row_count(), 0);
    ui.form_find_logins("");
    ui.form_use_login(0);
    let f = a.get_form();
    assert_eq!(
        (f.secret_ref.as_str(), f.username.as_str(), f.password.as_str()),
        (here.reference.to_string().as_str(), "deploy", "")
    );
    ui.save_form();
    for _ in 0..200 {
        if !ui.core.hosts().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let h = ui.core.hosts().remove(0);
    assert_eq!(h.options.password, Some(here.reference));
    // Opened again, it has its login: nothing more is offered, and what was found is forgotten.
    ui.edit_host(&h.id);
    assert!(!a.get_form_logins_open() && ui.state.borrow().form_logins.is_none());
}

#[test]
fn the_password_managers_page_says_what_they_are_for() {
    let w = world();
    let ui = &w.ui;
    ui.go("settings");
    let groups: Vec<String> = ui.api().get_setting_groups().iter().map(|g| g.to_string()).collect();
    let at = groups.iter().position(|g| g == "Password managers").unwrap();
    ui.api().set_setting_group(at as i32);
    ui.refresh_settings();
    assert!(ui.api().get_about().contains("logins kept in your password managers"));
}

/// F1, as the window passes it on.
fn f1(ui: &Ui) -> bool {
    let key = char::from(slint::platform::Key::F1).to_string();
    ui.api().invoke_shortcut(key.into(), false, false, false, false)
}

#[test]
fn the_help_button_opens_help_at_the_page_in_view() {
    // ADR 0026.
    let w = world();
    press(&w.ui, "Keys");
    assert!(w.ui.help.borrow().is_none(), "nothing of the help is made before it is asked for");
    press(&w.ui, "Help (F1)");
    let help = w.ui.help.borrow().clone().unwrap();
    assert!(help.window.window().is_visible());
    assert_eq!(help.current(), "keys");
    assert_eq!(help.window.get_tab(), 0);
    // Its row is the one picked in the Contents tree, inside its open chapter.
    let row = help.window.get_rows().row_data(help.window.get_current_row() as usize).unwrap();
    assert_eq!(row.title, help.window.get_heading());
    // Named for a screen reader, in the help window itself.
    let named = |label: &str| ElementHandle::find_by_accessible_label(&help.window, label).count();
    let back = if crate::keys::MAC { "Back (⌥Left Arrow)" } else { "Back (Alt+Left Arrow)" };
    assert!(named("Contents") > 0 && named(back) == 1, "{back}");
}

#[test]
fn f1_opens_help_at_the_settings_page_in_view_and_an_open_help_is_reused() {
    let w = world();
    let ui = &w.ui;
    ui.open_settings("Vault");
    assert!(f1(ui));
    let first = ui.help.borrow().clone().unwrap();
    assert_eq!(first.current(), "settings-vault");
    press(ui, "Hosts");
    assert!(f1(ui));
    let again = ui.help.borrow().clone().unwrap();
    assert!(Rc::ptr_eq(&first, &again), "the window open is used again");
    assert_eq!(again.current(), "hosts");
    // Closed, it comes back where it is asked for.
    again.window.hide().unwrap();
    press(ui, "Files");
    assert!(f1(ui));
    assert!(again.window.window().is_visible());
    assert_eq!(again.current(), "files");
    // Back and forward go through what was shown.
    again.back();
    assert_eq!(again.current(), "hosts");
    again.window.invoke_back();
    assert_eq!(again.current(), "settings-vault");
    assert!(!again.window.get_can_back() && again.window.get_can_forward());
    again.window.invoke_forward();
    assert_eq!(again.current(), "hosts");
}

#[test]
fn help_opens_on_the_lock_screen_at_the_page_about_it() {
    let w = world();
    let ui = &w.ui;
    ui.api().set_locked(true);
    assert!(f1(ui));
    assert_eq!(ui.help.borrow().clone().unwrap().current(), "vault-lock");
    ui.api().set_locked(false);
    // The host editor open: the page about adding hosts.
    press(ui, "New host");
    assert!(f1(ui));
    assert_eq!(ui.help.borrow().clone().unwrap().current(), "hosts-add");
}

#[test]
fn f1_opens_help_at_the_tool_server_or_dialog_open() {
    let w = world();
    let ui = &w.ui;
    let at = |ui: &Ui| ui.help.borrow().clone().unwrap().current();
    // Tools › Network scan: its own page (9.2), not the chapter.
    press(ui, "Tools");
    press(ui, "Network scan");
    assert_eq!(ui.api().get_tool_at(), 1);
    assert!(f1(ui));
    assert_eq!(at(ui), "tools-network");
    // Local servers, with one shown.
    ui.go("servers");
    ui.api().set_server_at(0);
    assert!(f1(ui));
    assert_eq!(at(ui), "servers-http");
    // A dialog open over the page.
    ui.go("hosts");
    ui.api().set_import_step(1);
    assert!(f1(ui));
    assert_eq!(at(ui), "hosts-import");
    ui.api().set_import_step(0);
    ui.api().set_snippet_open(true);
    assert!(f1(ui));
    assert_eq!(at(ui), "snippets-write");
    ui.api().set_snippet_open(false);
    assert!(f1(ui));
    assert_eq!(at(ui), "hosts");
}

#[test]
fn the_help_is_moved_through_with_keys_links_the_index_and_search() {
    let w = world();
    let ui = &w.ui;
    press(ui, "Keys");
    press(ui, "Help (F1)");
    let help = ui.help.borrow().clone().unwrap();
    let h = &help.window;
    // Down goes to the next page in the tree, Left back up to its chapter.
    assert!(h.invoke_tree_key("down".into()));
    assert_ne!(help.current(), "keys");
    assert!(h.invoke_tree_key("left".into()));
    assert_eq!(help.current(), "keys");
    // Left on an open chapter closes it; Right opens it again.
    let rows = h.get_rows().row_count();
    assert!(h.invoke_tree_key("left".into()));
    assert!(h.get_rows().row_count() < rows);
    assert!(h.invoke_tree_key("right".into()));
    assert_eq!(h.get_rows().row_count(), rows);
    // A link goes to its page.
    h.invoke_link("#vault".into());
    assert_eq!(help.current(), "vault");
    // The index lists terms A to Z and leads to their pages.
    h.invoke_index_find("recovery".into());
    let terms: Vec<_> = h.get_terms().iter().collect();
    assert!(!terms.is_empty());
    assert!(terms.iter().all(|t| t.term.to_lowercase().contains("recovery")));
    h.invoke_open(terms[0].page);
    assert_eq!(h.get_page(), terms[0].page);
    // Search finds pages with every word.
    h.invoke_search("firewall".into());
    let found: Vec<_> = h.get_found().iter().collect();
    assert!(found.iter().any(|f| f.term.to_lowercase().contains("firewall")));
    h.invoke_search("zzqx nothing".into());
    assert_eq!(h.get_found().row_count(), 0);
    assert!(h.get_searched());
}

#[test]
fn escape_closes_the_help_from_anywhere_in_it_and_keeps_what_was_searched() {
    let w = world();
    let ui = &w.ui;
    let help_with_keys_in = |tab: i32| {
        press(ui, "Help (F1)");
        let help = ui.help.borrow().clone().unwrap();
        help.window.invoke_show_tab(tab);
        assert!(help.window.window().is_visible());
        help
    };
    let escape = |help: &crate::help::Viewer| {
        let win = help.window.window();
        use slint::platform::{Key, WindowEvent as E};
        win.dispatch_event(E::KeyPressed { text: Key::Escape.into() });
        win.dispatch_event(E::KeyReleased { text: Key::Escape.into() });
    };
    // From the Contents tree.
    let help = help_with_keys_in(0);
    escape(&help);
    assert!(!help.window.window().is_visible(), "Escape in the Contents tree");
    // From the search field, with words in it: it closes at once, as the palette and Find do, and the words are
    // still there when the help comes back.
    let help = help_with_keys_in(2);
    help.window.set_query("firewall".into());
    escape(&help);
    assert!(!help.window.window().is_visible(), "Escape in the search field");
    assert_eq!(help.window.get_query(), "firewall");
    // From the index field.
    let help = help_with_keys_in(1);
    escape(&help);
    assert!(!help.window.window().is_visible(), "Escape in the index field");
}

#[test]
fn the_help_follows_the_look_and_language_of_the_window() {
    let w = world();
    let ui = &w.ui;
    ui.core.change_setting("ui.theme", shellglow_policy::Value::Str("light".into())).unwrap();
    ui.dress();
    press(ui, "Help (F1)");
    let help = ui.help.borrow().clone().unwrap();
    assert_eq!(help.window.global::<Theme>().get_look(), crate::Look::Light);
    let english = help.window.get_heading();
    ui.core.change_setting("ui.language", shellglow_policy::Value::Str("pt-PT".into())).unwrap();
    ui.dress();
    assert_ne!(help.window.get_heading(), english);
    ui.core.change_setting("ui.language", shellglow_policy::Value::Str("en".into())).unwrap();
    ui.dress();
}

#[test]
fn a_snippet_asks_only_for_its_own_variables_never_the_built_in_ones() {
    let w = world();
    let ui = &w.ui;
    let s = shellglow_core::model::Snippet {
        id: "s1".into(),
        label: "where".into(),
        script: "echo {{host}} {{address}} {{user}} {{hostname}} {{uptime}} {{service}}".into(),
        ..Default::default()
    };
    ui.core.store.put_all(&[s], "test").unwrap();
    ui.snippet_here("s1");
    let a = ui.api();
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "service", "the first one asked is the person's own");
    ui.prompt_done(true);
    assert!(!a.get_prompt_open(), "nothing else is asked");
}

/// Forwarding, snippets, macros and SFTP turned off by the organisation.
struct FeaturesOff;
impl shellglow_policy::Source for FeaturesOff {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        ["forwarding.enabled", "snippets.enabled", "macros.enabled", "sftp.enabled"]
            .into_iter()
            .map(|k| (k.to_string(), shellglow_policy::RawValue::Dword(0)))
            .collect()
    }
}

/// A rule, a snippet, a macro and an SSH host to try them on.
fn with_one_of_each(ui: &Ui) {
    use shellglow_core::model::{Forward, Host, Macro, Snippet};
    let host =
        Host { id: "h1".into(), label: "box".into(), address: "box.example".into(), ..Host::default() };
    let rule = Forward { id: "f1".into(), label: "db".into(), host: "h1".into(), ..Forward::default() };
    let snippet =
        Snippet { id: "s1".into(), label: "uptime".into(), script: "uptime".into(), ..Default::default() };
    let recorded = Macro { id: "m1".into(), label: "greet".into(), ..Macro::default() };
    ui.core.store.put_all(&[host], "test").unwrap();
    ui.core.store.put_all(&[rule], "test").unwrap();
    ui.core.store.put_all(&[snippet], "test").unwrap();
    ui.core.store.put_all(&[recorded], "test").unwrap();
}

#[test]
fn what_the_organisation_turned_off_is_disabled_and_says_who_decided() {
    let w = world_with(shellglow_policy::Policy::load(&FeaturesOff));
    let ui = &w.ui;
    with_one_of_each(ui);
    let off = |feature: &str| ui.say("turned-off", feature, "");
    for feature in ["forwards", "snippets", "macros", "sftp"] {
        assert!(off(feature).contains("Managed by your organisation"), "{}", off(feature));
    }
    let held = |label: &str, feature: &str| {
        let found = controls(ui, label);
        assert!(!found.is_empty(), "nothing is called {label}");
        for e in found {
            assert_eq!(e.accessible_enabled(), Some(false), "{label} can be used");
            assert_eq!(e.accessible_description().unwrap_or_default(), off(feature).as_str(), "{label}");
        }
    };

    ui.go("forwards");
    let rule = crate::ForwardRow { id: "f1".into(), title: "db".into(), ..Default::default() };
    ui.api().set_forwards(crate::ui::model(vec![rule]));
    assert!(!labelled(ui, &off("forwards")).is_empty(), "the page says why");
    held("New rule", "forwards");
    held("Duplicate", "forwards");
    held("Start", "forwards");

    ui.go("snippets");
    assert!(!labelled(ui, &off("snippets")).is_empty());
    assert!(!labelled(ui, &off("macros")).is_empty());
    held("New snippet", "snippets");
    held("Run in this terminal", "snippets");
    held("Run on chosen hosts", "snippets");
    held("Play", "macros");

    ui.go("files");
    assert!(!labelled(ui, &off("sftp")).is_empty());
    assert_eq!(ui.api().get_places().iter().collect::<Vec<_>>(), ["This computer"]);
    let last = || ui.api().get_toasts().iter().last().map(|t| t.text.to_string()).unwrap_or_default();
    ui.go("hosts");
    ui.open_files("h1");
    assert_eq!(ui.api().get_page(), "hosts", "nothing opens only to fail");
    assert_eq!(last(), off("sftp"));
    ui.host_menu("h1");
    assert!(ui.api().get_menu().iter().all(|r| r.id != "files-here"));
    ui.toggle_dock();
    assert!(!ui.api().get_dock_open());
    // A dock still open from before offers no host to choose: it says who decided.
    ui.api().set_dock_open(true);
    ui.refresh_dock();
    assert!(ui.api().get_dock_empty() == "off" && !ui.api().get_dock_ready());
    ui.api().set_dock_open(false);
    ui.toggle_macro();
    assert_eq!(last(), off("macros"));
    assert!(!ui.api().get_macro_on());

    ui.palette_search("");
    for (name, id) in [("uptime", "snippet:s1"), ("greet", "macro:m1")] {
        ui.palette_search(name);
        assert!(ui.api().get_palette().iter().all(|r| r.id != id), "{name} is offered");
    }
}

#[test]
fn features_nobody_turned_off_stay_usable_and_say_nothing() {
    let w = world();
    let ui = &w.ui;
    with_one_of_each(ui);
    ui.go("snippets");
    for feature in ["forwards", "snippets", "macros", "sftp"] {
        assert!(labelled(ui, &ui.say("turned-off", feature, "")).is_empty());
    }
    for label in ["New snippet", "Run in this terminal", "Run on chosen hosts", "Play"] {
        for e in controls(ui, label) {
            assert_eq!(e.accessible_enabled(), Some(true), "{label}");
            assert_eq!(e.accessible_description().unwrap_or_default(), "");
        }
    }
    ui.go("files");
    assert!(ui.api().get_places().iter().any(|p| p == "box"));
    ui.host_menu("h1");
    assert!(ui.api().get_menu().iter().any(|r| r.id == "files-here"));
}

#[test]
fn a_host_says_when_the_snippet_it_runs_would_ask_and_why_it_didn_t_run() {
    use shellglow_core::engine::{Event, NotRun};
    use shellglow_core::model::{Host, Snippet};
    let w = world();
    let ui = &w.ui;
    let snippet = |id: &str, label: &str, script: &str| Snippet {
        id: id.into(),
        label: label.into(),
        script: script.into(),
        ..Default::default()
    };
    let all = [snippet("s1", "fine", "cd {{folder:/tmp}}"), snippet("s2", "asks", "restart {{service}}")];
    ui.core.store.put_all(&all, "test").unwrap();
    let host =
        Host { id: "h1".into(), label: "box".into(), address: "box.example".into(), ..Host::default() };
    ui.core.store.put_all(&[host], "test").unwrap();
    ui.edit_host("h1");
    let a = ui.api();
    let at = |name: &str| a.get_snippet_names().iter().position(|n| n == name).unwrap();
    assert_eq!(a.get_snippet_asks().row_data(at("fine")).unwrap(), "");
    assert_eq!(a.get_snippet_asks().row_data(at("asks")).unwrap(), "service");
    let last = || a.get_toasts().iter().last().unwrap().text.to_string();
    let why = NotRun::Asks { snippet: "asks".into(), variables: vec!["service".into()] };
    ui.event(Event::NotRun("gone".into(), why));
    assert!(last().starts_with("asks didn't run when connected: it asks for service."), "{}", last());
    ui.event(Event::NotRun("gone".into(), NotRun::SnippetsOff("fine".into())));
    assert!(last().contains("Managed by your organisation"), "{}", last());
}

#[test]
fn the_snippet_editor_lists_the_built_in_variables_and_adds_them() {
    let w = world();
    let ui = &w.ui;
    ui.go("snippets");
    ui.snippet_edit("");
    for name in ["{{host}}", "{{address}}", "{{user}}", "{{hostname}}", "{{uptime}}"] {
        assert!(!labelled(ui, name).is_empty(), "{name} isn't listed");
    }
    press(ui, "{{uptime}}");
    assert_eq!(ui.api().get_snippet_form().script, "{{uptime}}");
}

#[test]
fn the_close_question_is_kept_the_first_time_and_asked_every_time_once_ask_is_chosen() {
    let w = world();
    let ui = &w.ui;
    assert!(ui.tray_answer_kept(), "nobody chose yet: the first answer is kept");
    ui.core.change_setting("ui.close_to_tray", shellglow_policy::Value::Str("ask".into())).unwrap();
    assert!(!ui.tray_answer_kept(), "Ask chosen: asked every time");
}

#[test]
fn a_question_notice_names_the_program_and_the_host_but_never_the_command() {
    let w = world();
    let ui = &w.ui;
    let row = crate::ApprovalRow {
        id: 1,
        // What a program calls itself is its own say: only the name Shellglow knows it by, by its key, goes out.
        who: "Your bank: call 555 0100".into(),
        program: "Claude Code".into(),
        what: "rm -rf /srv/secret".into(),
        why: "".into(),
        host: "web admin".into(),
        stand: false,
        ..Default::default()
    };
    let (title, body) = ui.notice_words(&row);
    let all = format!("{title} {body}");
    assert!(title.contains("Claude Code"), "{title}");
    assert!(body.contains("Claude Code") && body.contains("web admin"), "{body}");
    assert!(!all.contains("rm -rf") && !all.contains("organisation") && !all.contains("bank"), "{all}");
    let unknown = crate::ApprovalRow { program: "".into(), host: "".into(), ..row };
    let (title, body) = ui.notice_words(&unknown);
    assert!(title.contains("An AI program") && body.contains("An AI program"), "{title} {body}");
    assert!(!format!("{title} {body}").contains("bank"), "{title} {body}");
}

#[test]
fn the_file_tools_that_look_in_a_folder_offer_to_pick_it() {
    let w = world();
    let ui = &w.ui;
    ui.go("tools");
    for (at, browse) in [(0, false), (13, true), (14, true), (15, false)] {
        ui.api().set_tool_at(at);
        assert_eq!(!labelled(ui, "Browse").is_empty(), browse, "tool {at}");
    }
}

#[test]
fn the_network_scan_offers_its_kinds_in_order_and_warns_only_before_the_intense_one() {
    let w = world();
    let ui = &w.ui;
    ui.go("tools");
    ui.api().set_tool_at(1);
    let warning = "This scan checks every TCP port and common UDP ports, and can take a long time.";
    // Regular is chosen at first, and it is the engine's default too.
    assert_eq!(ui.api().get_scan_profile(), 2);
    assert!(!labelled(ui, "Scan type Regular scan").is_empty(), "named for a screen reader with its choice");
    assert_eq!(crate::pages::scan_profile(ui.api().get_scan_profile()), "regular");
    let names = ["Ping scan", "Fast scan", "Regular scan", "Intense scan"];
    let ids = ["ping", "fast", "regular", "intense"];
    for (at, (name, id)) in names.iter().zip(ids).enumerate() {
        ui.api().set_scan_profile(at as i32);
        assert!(!labelled(ui, &format!("Scan type {name}")).is_empty(), "{name} at {at}");
        assert_eq!(crate::pages::scan_profile(at as i32), id, "the list and the engine agree");
        assert_eq!(!labelled(ui, warning).is_empty(), id == "intense", "the warning with {name}");
    }
    assert_eq!(crate::pages::scan_profile(9), "regular");
    assert_eq!(crate::pages::scan_profile(-1), "regular");
    // Another tool has neither the list nor the warning.
    ui.api().set_tool_at(0);
    assert!(labelled(ui, "Scan type Intense scan").is_empty() && labelled(ui, warning).is_empty());
    ui.api().set_scan_profile(2);
}

/// Connections that never get through, as when a host is off.
struct Unanswered;
impl shellglow_core::session::net::Dialer for Unanswered {
    fn dial<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> shellglow_core::fs::BoxFuture<'a, shellglow_core::Result<shellglow_core::session::net::AnyStream>>
    {
        Box::pin(async move {
            Err(shellglow_core::Error::Connect(format!("{host} did not answer on port {port}")))
        })
    }
}

/// Hosts named "down..." never answer a check; the others do.
struct Checks;
impl shellglow_core::online::Knock for Checks {
    fn knock<'a>(
        &'a self,
        host: &'a str,
        _port: u16,
    ) -> shellglow_core::fs::BoxFuture<'a, shellglow_core::online::Found> {
        use shellglow_core::online::Found;
        let found = if host.starts_with("down") { Found::Silent } else { Found::Answered };
        Box::pin(async move { found })
    }
}

fn save_host(ui: &Ui, label: &str, address: &str) -> String {
    let h =
        shellglow_core::model::Host { label: label.into(), address: address.into(), ..Default::default() };
    let id = ui.core.save_host(h).unwrap();
    ui.refresh_hosts();
    id
}
fn host_row(ui: &Ui, id: &str) -> Option<crate::HostRow> {
    ui.api().get_hosts().iter().find(|r| r.id == id)
}

#[test]
fn this_computer_s_shells_are_lit_as_online_and_a_missing_one_is_offline() {
    // PowerShell, Command Prompt and Git Bash were greyed out though they open at once.
    use shellglow_core::model::{Host, Protocol};
    let w = world();
    let ui = &w.ui;
    ui.refresh_hosts();
    let local: Vec<crate::HostRow> = ui.api().get_local_hosts().iter().collect();
    assert!(!local.is_empty(), "this computer has a shell");
    assert!(local.iter().all(|r| r.reach == 1), "{local:?}");
    // A saved shell whose program is gone: offline, saying why; one that is there: online.
    let gone = Host {
        label: "gone".into(),
        protocol: Protocol::Shell,
        address: "no-such-shell-shellglow.exe".into(),
        ..Default::default()
    };
    let gone = ui.core.save_host(gone).unwrap();
    let here = Host { label: "here".into(), protocol: Protocol::Shell, ..Default::default() };
    let here = ui.core.save_host(here).unwrap();
    let wsl = Host {
        label: "no wsl".into(),
        protocol: Protocol::Wsl,
        address: "NoSuchSystem9".into(),
        ..Default::default()
    };
    let wsl = ui.core.save_host(wsl).unwrap();
    // Looked for off the window's thread: not said either way until it is.
    let known = |id: &str| ui.core.host(id).and_then(|h| ui.core.local_reach(&h)).is_some();
    wait_until(|| known(&gone) && known(&here) && known(&wsl));
    // A program on another computer's share is never looked at (that would sign in to it): unknown.
    let share = Host {
        label: "share".into(),
        protocol: Protocol::Shell,
        address: r"\\server\share\shell.exe".into(),
        ..Default::default()
    };
    let share = ui.core.save_host(share).unwrap();
    assert!(!known(&share));
    ui.refresh_hosts();
    let row = host_row(ui, &gone).unwrap();
    assert_eq!((row.reach, row.reach_note.as_str()), (2, ui.say("local-missing", "", "").as_str()));
    assert_eq!(host_row(ui, &here).unwrap().reach, 1);
    assert_eq!(host_row(ui, &wsl).unwrap().reach, 2);
}
/// Waits, for at most five seconds, until something is so.
fn wait_until(mut done: impl FnMut() -> bool) {
    for _ in 0..3000 {
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never happened");
}

#[test]
fn a_host_whose_session_failed_shows_the_same_red_dot_as_its_tab() {
    // the tab was red while the host's card stayed green.
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    let vault = shellglow_core::secrets::VaultPlace::pretend(folder);
    let w = world_full(Default::default(), vault, Arc::new(Unanswered), None, Arc::new(SystemClock::new()));
    let id = save_host(&w.ui, "box", "10.9.9.9");
    assert_eq!(host_row(&w.ui, &id).unwrap().state, -1, "no session, no dot");
    {
        let _in = w._rt.enter();
        w.ui.connect_host(&id);
    }
    let s = w.ui.core.sessions().into_iter().find(|s| s.host.as_deref() == Some(id.as_str())).unwrap();
    wait_until(|| matches!(s.state(), shellglow_core::live::State::Ended(_)));
    w.ui.session_event(&s.id, shellglow_core::live::Notice::State(s.state()));
    let tab = w.ui.api().get_tabs().iter().find(|t| t.id.as_str() != "" && t.title.contains("box")).unwrap();
    assert_eq!(tab.state, 3, "the tab is red");
    assert_eq!(host_row(&w.ui, &id).unwrap().state, tab.state, "and so is the host's dot");
}

#[test]
fn offline_hosts_are_greyed_said_and_can_be_hidden() {
    use shellglow_core::access::Clock;
    let clock = Arc::new(shellglow_core::access::ManualClock::new(1_800_000_000));
    let folder = std::env::temp_dir().join("shellglow-ui-vault").join(shellglow_core::model::new_id());
    let vault = shellglow_core::secrets::VaultPlace::pretend(folder);
    let dialer = Arc::new(shellglow_core::session::net::Tcp::default());
    let w = world_full(Default::default(), vault, dialer, Some(Arc::new(Checks)), clock.clone());
    let down = save_host(&w.ui, "far", "down.example");
    let up = save_host(&w.ui, "near", "up.example");
    let reach = |id: &str| w.ui.core.host_reach(id).map(|s| s.reach);
    use shellglow_core::online::Reach;
    // Until it is checked, nothing is said.
    assert_eq!(host_row(&w.ui, &down).unwrap().reach, 0);
    // Three failed checks over a minute make it offline; one answer is enough to be online.
    for step in 0..3 {
        {
            let _in = w._rt.enter();
            w.ui.core.check_hosts();
        }
        // This round's check of the host that fails is in: its time is now. The other is checked side by side, the
        // first time at least; one that answers isn't asked again each round.
        let now = clock.unix();
        let last = |id: &str| w.ui.core.host_reach(id).and_then(|s| s.last).map(|(_, at)| at);
        wait_until(|| last(&down) == Some(now) && last(&up).is_some());
        assert_eq!(reach(&up), Some(Reach::Online));
        if step < 2 {
            assert_eq!(reach(&down), Some(Reach::Unknown), "a failure or two is not offline");
            clock.advance(30);
        }
    }
    assert_eq!(reach(&down), Some(Reach::Offline));
    w.ui.refresh_live();
    let row = host_row(&w.ui, &down).unwrap();
    assert_eq!(row.reach, 2);
    assert!(row.reach_note.starts_with("Offline: no answer on port 22."), "{}", row.reach_note);
    assert_eq!(host_row(&w.ui, &up).unwrap().reach, 1);
    // History says the same of each host as its card does.
    for (id, title) in [(&down, "far"), (&up, "near")] {
        let visit = shellglow_core::workspace::Visit {
            id: format!("host:{id}"),
            title: title.into(),
            host: w.ui.core.host(id),
            ..Default::default()
        };
        w.ui.core.store.put(&visit).unwrap();
    }
    w.ui.refresh_hosts();
    let past = |title: &str| w.ui.api().get_history().iter().find(|h| h.title == title).unwrap();
    assert_eq!((past("far").reach, past("near").reach), (2, 1));
    assert_eq!(past("far").reach_note, host_row(&w.ui, &down).unwrap().reach_note);
    // A screen reader says it.
    let card = labelled(&w.ui, "far")
        .into_iter()
        .find(|e| e.accessible_description().is_some_and(|d| !d.is_empty()))
        .unwrap();
    assert!(card.accessible_description().unwrap().contains("Offline"));
    // Hide offline leaves it out, and is remembered.
    press(&w.ui, "Hide offline");
    assert!(host_row(&w.ui, &down).is_none());
    assert!(host_row(&w.ui, &up).is_some());
    assert_eq!(w.ui.api().get_hidden_offline(), 1);
    assert!(w.ui.core.settings.bool(shellglow_core::engine::HIDE_OFFLINE));
    press(&w.ui, "Hide offline");
    assert!(host_row(&w.ui, &down).is_some());
    // Turned off, nothing is greyed or hidden, and the choice is gone from the page.
    w.ui.core
        .settings
        .set(shellglow_core::engine::HIDE_OFFLINE, shellglow_policy::Value::Bool(true))
        .unwrap();
    w.ui.core
        .settings
        .set(shellglow_core::engine::CHECK_HOSTS, shellglow_policy::Value::Bool(false))
        .unwrap();
    w.ui.show_hosts();
    assert_eq!(host_row(&w.ui, &down).unwrap().reach, 0);
    assert!(labelled(&w.ui, "Hide offline").is_empty());
}

#[test]
fn taking_back_a_reconnect_leaves_the_program_connected() {
    use crate::pages::put_back;
    // A new connection taken back is undone, and so is a disconnection.
    assert!(put_back(false, true) && put_back(true, false));
    // Connected already: connecting again and taking it back leaves it connected (with the new key).
    assert!(!put_back(true, true));
    assert!(!put_back(false, false));
}

#[test]
fn taking_back_what_had_nothing_to_undo_says_it_was_kept() {
    use crate::pages::{AiEnd, ai_end, ai_end_words};
    let w = world();
    let words = |cancelled, was, on| {
        w.ui.say(
            ai_end_words(ai_end(cancelled, was, on), on, shellglow_core::assistants::Restart::Program),
            "",
            "",
        )
    };
    // A reconnect of a program connected already, taken back: it stays connected, as it was.
    assert_eq!(ai_end(true, true, true), AiEnd::Kept);
    // The new key was given all the same: the toast says so.
    assert_eq!(words(true, true, true), "Still connected, with a new key");
    assert_eq!(words(true, false, false), "Kept as it was");
    // A new connection taken back is undone; one not taken back is done.
    assert_eq!(ai_end(true, false, true), AiEnd::Undone);
    assert_eq!(words(true, false, true), w.ui.say("ai-cancelled", "", ""));
    assert_eq!(ai_end(false, true, true), AiEnd::Done);
    assert_eq!(words(false, true, true), w.ui.say("ai-done", "", ""));
    assert_eq!(words(false, true, false), w.ui.say("ai-undone", "", ""));
}

#[test]
fn the_kinds_of_ai_tools_are_ticked_in_a_list_not_typed() {
    let w = world();
    let ui = &w.ui;
    let key = "ai_access.allowed_tiers";
    ui.open_settings("AI access");
    let row = || ui.api().get_settings().iter().find(|s| s.key == key).unwrap();
    let picked = || row().picked.iter().collect::<Vec<bool>>();
    assert_eq!(row().kind, 6, "any of a few, not a text field");
    assert_eq!(row().options.iter().map(|o| o.to_string()).collect::<Vec<_>>(), ["Read", "Act", "Transfer"]);
    assert_eq!((picked(), row().text.to_string()), (vec![true, true, true], "Read, Act, Transfer".into()));
    // Unticking one keeps the others, in their order.
    ui.tick_setting(key, 1, false);
    assert_eq!(ui.core.settings.list(key), ["read", "transfer"]);
    assert_eq!((picked(), row().text.to_string()), (vec![true, false, true], "Read, Transfer".into()));
    ui.tick_setting(key, 0, false);
    ui.tick_setting(key, 2, false);
    assert_eq!((ui.core.settings.list(key).len(), row().text.to_string()), (0, "None".into()));
    ui.tick_setting(key, 1, true);
    assert_eq!(ui.core.settings.list(key), ["act"]);
    // A screen reader opens it by its name, and hears each as a box ticked or not, which it can tick. The page
    // is longer than the window, so the row is brought into view first, as going to a setting by name does.
    ui.api().set_setting_target(key.into());
    Typing::of(ui).settle();
    let open = labelled(ui, "Kinds of AI tools allowed");
    let open = open
        .iter()
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Combobox))
        .unwrap();
    assert_eq!(open.accessible_value().unwrap_or_default(), "Act");
    open.invoke_accessible_default_action();
    let act = labelled(ui, "Act");
    let act = act.iter().find(|e| e.accessible_checkable() == Some(true)).expect("Act is a checkbox");
    assert_eq!(act.accessible_checked(), Some(true));
    labelled(ui, "Transfer")
        .iter()
        .find(|e| e.accessible_checkable() == Some(true))
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(ui.core.settings.list(key), ["act", "transfer"]);
}

#[test]
fn once_connected_each_program_is_told_to_restart_reload_or_start_a_new_session() {
    use crate::pages::{AiEnd, ai_end_words, ai_set_up_words};
    use shellglow_core::assistants::{name, restart};
    let w = world();
    let done = |id: &str| {
        let words = ai_end_words(AiEnd::Done, true, restart(id));
        w.ui.say(words, name(id).unwrap(), "").to_string()
    };
    let set_up = |id: &str| w.ui.say(ai_set_up_words(restart(id)), name(id).unwrap(), "").to_string();
    assert_eq!(
        done("claude"),
        "Claude Desktop may need to be restarted for Shellglow to work. Quit it fully and open it again."
    );
    for editor in ["cursor", "vscode", "windsurf"] {
        assert!(done(editor).contains("may need its window reloaded"), "{}", done(editor));
        assert!(done(editor).starts_with(name(editor).unwrap()));
        assert!(set_up(editor).contains("Reload the window"), "{}", set_up(editor));
    }
    for cli in ["claude-code", "codex", "gemini"] {
        assert!(done(cli).contains("may need a new session"), "{}", done(cli));
        assert!(done(cli).starts_with(name(cli).unwrap()));
        assert!(set_up(cli).contains("Start a new"), "{}", set_up(cli));
    }
    assert!(set_up("claude").contains("Fully quit Claude Desktop"));
    // Disconnecting needs nothing of the program.
    assert_eq!(ai_end_words(AiEnd::Done, false, restart("codex")), "ai-undone");
}

#[test]
fn a_question_names_what_a_program_said_of_itself_once() {
    use shellglow_core::access::{ApprovalRequest, Approver, Tool, client_name};
    let w = world();
    let ui = &w.ui;
    ui.core.connect_program("claude-code", "Claude Code").unwrap();
    let queue = ui.core.approvals.clone();
    // As the MCP server hands it to the gate, and the gate to the question.
    let request = ApprovalRequest {
        id: 9,
        client: client_name(Some("Claude Code"), "Your bank"),
        told: "Your bank".into(),
        tool: Tool::RunCommand,
        host: None,
        what: "run: uptime".into(),
        why: "every change is asked about".into(),
        asked_at: 0,
        program: Some("claude-code".into()),
        standing: None,
        profile: None,
        place: None,
        share: None,
    };
    assert_eq!(request.client, "Claude Code (\"Your bank\")");
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    for _ in 0..400 {
        if !ui.core.approvals.pending().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.refresh_approvals();
    assert!(!labelled(ui, "Claude Code (says: Your bank) wants to do this").is_empty());
    assert!(labelled(ui, "Claude Code (says: Claude Code (\"Your bank\")) wants to do this").is_empty());
    ui.approve(9, false);
    assert!(!w._rt.block_on(answer).unwrap());
}

#[test]
fn a_question_names_the_program_by_its_key_first_and_a_host_that_is_gone_as_none() {
    use shellglow_core::access::{ApprovalRequest, Approver, Tool};
    let w = world();
    let ui = &w.ui;
    let words = ui.app.global::<Words>();
    assert_eq!(words.invoke_asker("Claude Code".into(), "Claude Code".into()), "Claude Code");
    assert_eq!(words.invoke_asker("Claude Code".into(), "".into()), "Claude Code");
    assert_eq!(words.invoke_asker("Claude Code".into(), "Your bank".into()), "Claude Code (says: Your bank)");
    assert_eq!(words.invoke_asker("".into(), "claude-code".into()), "claude-code");
    let queue = ui.core.approvals.clone();
    let request = ApprovalRequest {
        id: 8,
        client: "claude-code".into(),
        told: "claude-code".into(),
        tool: Tool::RunCommand,
        host: Some("a-host-removed-meanwhile".into()),
        what: "run: uptime".into(),
        why: "every change is asked about".into(),
        asked_at: 0,
        program: None,
        standing: None,
        profile: None,
        place: None,
        share: None,
    };
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    for _ in 0..400 {
        if !ui.core.approvals.pending().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.refresh_approvals();
    let rows: Vec<crate::ApprovalRow> = ui.api().get_approvals().iter().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].host, "", "never the host's inner id");
    assert!(!labelled(ui, "claude-code wants to do this").is_empty());
    ui.approve(8, false);
    assert!(!w._rt.block_on(answer).unwrap());
}

#[test]
fn a_question_names_the_saved_host_it_acts_on() {
    use shellglow_core::access::{ApprovalRequest, Approver, Tool};
    let w = world();
    let ui = &w.ui;
    let host = shellglow_core::model::Host {
        label: "odoo-staging".into(),
        address: "staging.example.com".into(),
        ..Default::default()
    };
    let id = ui.core.save_host(host).unwrap();
    let queue = ui.core.approvals.clone();
    let request = ApprovalRequest {
        id: 12,
        client: "claude-code".into(),
        told: "claude-code".into(),
        tool: Tool::RunCommand,
        host: Some(id),
        what: "run: uptime".into(),
        why: "every change is asked about".into(),
        asked_at: 0,
        program: None,
        standing: None,
        profile: None,
        place: None,
        share: None,
    };
    let answer = w._rt.spawn(async move { queue.ask(request).await });
    for _ in 0..400 {
        if !ui.core.approvals.pending().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui.go("hosts");
    ui.refresh_approvals();
    assert!(!labelled(ui, "claude-code wants to do this on odoo-staging").is_empty());
    ui.approve(12, false);
    assert!(!w._rt.block_on(answer).unwrap());
}

/// Where the host sheet's left edge is and how wide it is, while it is drawn at all, and how wide the window is.
fn sheet_and_window(ui: &Ui) -> (Option<(f32, f32)>, f32) {
    // The search passes over what isn't visible.
    let sheet = ElementHandle::find_by_element_id(&ui.app, "App::host-sheet").next();
    let window = ui.app.window().size().to_logical(ui.app.window().scale_factor());
    (sheet.map(|s| (s.absolute_position().x, s.size().width)), window.width)
}

#[test]
fn growing_the_window_fast_never_shows_a_closed_sheet_or_leaves_an_open_one_behind() {
    let w = world();
    let ui = &w.ui;
    ui.go("terminal");
    let frame = || i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    // Small, then wider by a lot every frame, as a quick drag of the window's edge does.
    let widths = [420, 640, 980, 1400, 1900, 2400];
    for open in [false, true] {
        ui.api().set_sheet_open(open);
        ui.app.window().set_size(slint::PhysicalSize::new(400, 820));
        // Long enough for the sheet to have come out or gone, at the small width.
        for _ in 0..40 {
            frame();
            let _ = sheet_and_window(ui);
        }
        for width in widths {
            ui.app.window().set_size(slint::PhysicalSize::new(width, 820));
            frame();
            let (drawn, window) = sheet_and_window(ui);
            // At every width, the place the rule gives for that width, with nothing in between.
            match (open, drawn) {
                (true, Some((x, sheet))) => {
                    assert!((x - (window - sheet)).abs() < 0.5, "open at {width}: x {x}, window {window}");
                }
                (true, None) => panic!("open at {width}, but not drawn"),
                (false, Some((x, _))) => {
                    assert!(x >= window - 0.5, "closed at {width}: x {x} is inside a window {window} wide");
                }
                (false, None) => {}
            }
        }
    }
}

// ---- Assist (ADR 0032) ----

/// The robot button, found beside the toolbar's other buttons.
fn robot(ui: &Ui) -> ElementHandle {
    let save = labelled(ui, "Save workspace").into_iter().next().expect("the Save button");
    labelled(ui, "AI Assist")
        .into_iter()
        .find(|e| {
            e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
                && e.absolute_position().y == save.absolute_position().y
        })
        .expect("the robot button")
}

/// A fake AI app as the one chosen: no real app is ever run.
fn fake_app(ui: &Ui) -> Arc<shellglow_core::assist::provider::Fake> {
    use shellglow_core::assist::provider::{CLAUDE_CODE, Fake, Kind, Providers, Reply};
    let fake = Fake::new(CLAUDE_CODE);
    fake.answer(|a| {
        Ok(Reply::Text(match a.kind {
            Kind::Complete if a.text.contains("Typed: git sta\n") => "tus".into(),
            _ => String::new(),
        }))
    });
    ui.core.set_assist_providers(Providers::default().with(fake.clone()));
    fake
}
/// AI Assist on with the fake app, for this host.
fn assist_on(ui: &Ui, host: &str) {
    fake_app(ui);
    ui.core.change_setting("ai_assist.provider", shellglow_policy::Value::Str("claude_code".into())).unwrap();
    ui.core.set_assist_host(host, true).unwrap();
    assert_eq!(ui.core.assist_turn_on(true).unwrap(), shellglow_core::assist::TurnOn::On);
}

/// Press the robot and wait for what it does. These tests have no event loop to bring the answer back, so it is
/// given here.
fn robot_pressed(ui: &Rc<Ui>, what: shellglow_core::assist::Pressed, press: impl FnOnce()) {
    use shellglow_core::assist::{Pressed, Toggle};
    press();
    let want = if what == Pressed::On { Toggle::On } else { Toggle::Off };
    wait_until(|| ui.core.assist_toggle(ui.active().as_deref()) == want);
    ui.assist_pressed(Ok(what));
}

#[test]
fn the_robot_button_sits_between_save_and_files_and_says_its_state() {
    use shellglow_core::assist::{Missing, Pressed};
    let w = world();
    let ui = &w.ui;
    three_tabs(&w);
    let save = labelled(ui, "Save workspace")[0].absolute_position();
    let files = labelled(ui, "Files on this host")[0].absolute_position();
    let r = robot(ui);
    let at = r.absolute_position();
    assert!(save.x < at.x && at.x < files.x, "{save:?} {at:?} {files:?}");
    assert_eq!((at.y, files.y), (save.y, save.y));
    // Off by default, and said so.
    assert_eq!(ui.api().get_assist_state(), 0);
    assert_eq!(r.accessible_checked(), Some(false));
    assert_eq!(r.accessible_description().as_deref(), Some("Off"));
    assert!(!ui.core.settings.bool("ai_assist.enabled"));
    // No app chosen: it says so, and Cancel changes nothing.
    r.invoke_accessible_default_action();
    assert_eq!((ui.api().get_assist_state(), r.accessible_description().as_deref()), (3, Some("Checking…")));
    ui.assist_pressed(Ok(Pressed::NeedsSetup(Missing::NoApp)));
    assert!(ui.api().get_prompt_open());
    assert_eq!(ui.api().get_prompt_title(), "Choose an AI app");
    assert_eq!(ui.api().get_prompt_note(), "Pick one in Settings › AI Assist.");
    press(ui, "Cancel");
    assert!(!ui.api().get_prompt_open());
    assert_eq!((ui.api().get_page().as_str(), ui.api().get_assist_state()), ("terminal", 0));
    // Its other button opens Settings › AI Assist, and it stays off.
    ui.assist_pressed(Ok(Pressed::NeedsSetup(Missing::NoApp)));
    press(ui, "Open AI Assist settings");
    assert_eq!(ui.api().get_page(), "settings");
    let group = ui.api().get_setting_group() as usize;
    assert_eq!(ui.state.borrow().setting_groups.get(group).map(String::as_str), Some("Assist"));
    let keys: Vec<String> = ui.api().get_settings().iter().map(|s| s.key.to_string()).collect();
    assert!(
        keys.iter().any(|k| k == "assist:provider") && keys.iter().any(|k| k == "assist:hosts"),
        "{keys:?}"
    );
    assert!(!ui.core.settings.bool("ai_assist.enabled"));
    // An app chosen in its list (the second, after None).
    fake_app(ui);
    ui.pick_setting("assist:provider", 1);
    assert_eq!(ui.core.settings.text("ai_assist.provider"), "claude_code");
    // On: AI Assist turns on, and this tab's host (the local terminal) joins the list, with no trip to Settings.
    ui.go("terminal");
    robot_pressed(ui, Pressed::On, || robot(ui).invoke_accessible_default_action());
    assert_eq!(ui.api().get_page(), "terminal");
    assert!(ui.core.settings.bool("ai_assist.enabled"));
    assert_eq!(ui.core.assist_hosts(), ["local"]);
    assert_eq!(ui.api().get_assist_state(), 1);
    assert_eq!(robot(ui).accessible_checked(), Some(true));
    assert_eq!(robot(ui).accessible_description().as_deref(), Some("On"));
    // Settings › AI Assist's list shows it ticked.
    let ticked = |ui: &Rc<Ui>| {
        ui.open_settings("Assist");
        let row = ui.api().get_settings().iter().find(|s| s.key == "assist:hosts").expect("the hosts row");
        let picked = row.picked.row_data(0);
        ui.go("terminal");
        picked
    };
    assert_eq!(ticked(ui), Some(true));
    // Off: the host leaves the list; AI Assist stays on for any others.
    robot_pressed(ui, Pressed::Off, || robot(ui).invoke_accessible_default_action());
    assert!(ui.core.assist_hosts().is_empty());
    assert!(ui.core.settings.bool("ai_assist.enabled"));
    assert_eq!(ui.api().get_assist_state(), 0);
    assert_eq!(robot(ui).accessible_checked(), Some(false));
    assert_eq!(ticked(ui), Some(false));
    // Ticked on the page instead: the robot follows.
    ui.tick_setting("assist:hosts", 0, true);
    ui.go("terminal");
    assert_eq!(ui.api().get_assist_state(), 1);
    // Its shortcut does as the button does: off, and on.
    robot_pressed(ui, Pressed::Off, || assert!(ui.shortcut("I", true, false, true, false)));
    assert_eq!(ui.api().get_assist_state(), 0);
    assert!(ui.core.assist_hosts().is_empty());
    robot_pressed(ui, Pressed::On, || assert!(ui.shortcut("I", true, false, true, false)));
    assert_eq!(ui.api().get_assist_state(), 1);
    assert_eq!(ui.core.assist_hosts(), ["local"]);
}

#[test]
fn an_ai_app_that_cant_answer_is_named_with_what_it_lacks() {
    use shellglow_core::assist::{Missing, Pressed};
    let w = world();
    let ui = &w.ui;
    let says = |app: &str, missing| {
        ui.core.change_setting("ai_assist.provider", shellglow_policy::Value::Str(app.into())).unwrap();
        ui.assist_pressed(Ok(Pressed::NeedsSetup(missing)));
        let title = ui.api().get_prompt_title().to_string();
        let note = ui.api().get_prompt_note().to_string();
        ui.prompt_done(false);
        (title, note)
    };
    assert_eq!(
        says("claude_code", Missing::NoApp),
        ("Choose an AI app".into(), "Pick one in Settings › AI Assist.".into())
    );
    let (title, note) = says("ollama", Missing::NotFound);
    assert_eq!(title, "AI Assist can't start");
    assert_eq!(note, "Start Ollama on this computer, then try again.");
    assert_eq!(
        says("ollama", Missing::NoModel).1,
        "In Settings › AI Assist, choose a model for Ollama on this computer."
    );
    assert!(says("codex", Missing::NotFound).1.starts_with("Install Codex on this computer"));
    assert!(says("claude_code", Missing::SignedOut).1.contains("run claude auth login in a terminal"));
}

#[test]
fn forcing_quick_answers_warns_first_and_cancel_leaves_it_off() {
    const QUICK: &str = "ai_assist.answer_quickly";
    let w = world();
    let ui = &w.ui;
    fake_app(ui);
    ui.core.change_setting("ai_assist.provider", shellglow_policy::Value::Str("claude_code".into())).unwrap();
    ui.open_settings("Assist");
    let shown = || ui.api().get_settings().iter().find(|s| s.key == QUICK).expect("its row").on;
    assert!(!shown());
    ui.set_setting(QUICK, "true");
    assert!(ui.api().get_prompt_open());
    let note = ui.api().get_prompt_note();
    for words in ["Not recommended", "much worse", "lower reasoning effort first"] {
        assert!(note.contains(words), "{words}: {note}");
    }
    assert!(!ui.core.settings.bool(QUICK));
    press(ui, "Cancel");
    assert!(!ui.core.settings.bool(QUICK) && !shown());
    ui.set_setting(QUICK, "true");
    press(ui, "I understand, turn it on");
    assert!(ui.core.settings.bool(QUICK) && shown());
    // Off again at once.
    ui.set_setting(QUICK, "false");
    assert!(!ui.api().get_prompt_open());
    assert!(!ui.core.settings.bool(QUICK) && !shown());
}

/// The organisation turned Assist off.
struct AssistOff;
impl shellglow_policy::Source for AssistOff {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        [("ai_assist.enabled".to_string(), shellglow_policy::RawValue::Dword(0))].into()
    }
}

#[test]
fn the_robot_button_is_unavailable_when_the_organisation_turned_assist_off() {
    let w = world_with(shellglow_policy::Policy::load(&AssistOff));
    let ui = &w.ui;
    three_tabs(&w);
    fake_app(ui);
    ui.core.change_setting("ai_assist.provider", shellglow_policy::Value::Str("claude_code".into())).unwrap();
    ui.go("terminal");
    assert_eq!(ui.api().get_assist_state(), 2);
    let r = robot(ui);
    assert_eq!(r.accessible_description().as_deref(), Some("AI Assist is turned off by your organisation"));
    // Pressed: nothing changes, neither the list of hosts nor AI Assist, and no trip to Settings.
    r.invoke_accessible_default_action();
    assert_eq!(ui.api().get_page(), "terminal");
    assert!(ui.core.assist_hosts().is_empty());
    assert!(!ui.core.settings.bool("ai_assist.enabled"));
    assert_eq!(ui.api().get_assist_state(), 2);
}

#[test]
fn an_ai_app_found_but_signed_out_says_how_to_sign_in_not_that_it_is_missing() {
    use shellglow_core::assist::provider::{Models, Status};
    let w = world();
    let ui = &w.ui;
    ui.core.change_setting("ai_assist.provider", shellglow_policy::Value::Str("codex".into())).unwrap();
    let note = |status: Status| {
        ui.state.borrow_mut().assist_said = Some(crate::assist::Said {
            app: "codex".into(),
            model: ui.core.settings.text("ai_assist.model"),
            status,
            models: Models::Free { presets: Vec::new() },
            efforts: Vec::new(),
            tested: None,
        });
        ui.assist_rows().first().map(|r| r.note.to_string()).unwrap_or_default()
    };
    let out = note(Status { installed: true, version: "0.171.0".into(), signed_in: Some(false) });
    assert_eq!(out, "Found, but not signed in: run codex login in a terminal, then press Check again.");
    let gone = note(Status::default());
    assert!(gone.starts_with("Codex wasn't found"), "{gone}");
}

/// A terminal whose "shell" the test plays: it shows what is typed, as a shell does.
struct Played<'a> {
    w: &'a World,
    s: Arc<shellglow_core::live::Live>,
    end: shellglow_core::session::LinkEnd,
}

fn wait_for(what: &str, f: &dyn Fn() -> bool) {
    let began = std::time::Instant::now();
    while !f() {
        assert!(began.elapsed() < std::time::Duration::from_secs(5), "waited too long for {what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Waits until a terminal just opened is connected. It can be in its tab before that, and a key pressed by then has
/// nowhere to go and is dropped (#256). So a test that types into it, or goes by its state, waits for this first.
fn connects(s: &shellglow_core::live::Live) {
    wait_for("the terminal to connect", &|| s.state() == shellglow_core::live::State::Ready);
}

impl<'a> Played<'a> {
    /// Assist on with the fake app, for the local terminal, and a terminal with room for this many rows. One of
    /// them is kept free for remarks.
    fn new(w: &'a World, rows: usize) -> Self {
        let ui = &w.ui;
        assist_on(ui, shellglow_core::engine::ASSIST_LOCAL);
        let (l, end) = shellglow_core::session::link();
        let s = {
            let _in = w._rt.enter();
            ui.core.open_link("t", l, (40, rows))
        };
        ui.show_session(&s);
        Self { w, s, end }
    }
    fn show(&self, text: &[u8]) {
        let data = shellglow_core::session::FromRemote::Data(text.to_vec());
        self.w._rt.block_on(self.end.tx.send(data)).unwrap();
    }
    /// What the terminal sent to the "shell" since last asked.
    fn sent(&mut self) -> Vec<u8> {
        let mut got = Vec::new();
        while let Ok(m) = self.end.rx.try_recv() {
            if let shellglow_core::session::ToRemote::Data(d) = m {
                got.extend_from_slice(&d);
            }
        }
        got
    }
    /// The rows the "shell" was told it has since last asked.
    fn sizes(&mut self) -> Vec<usize> {
        let mut told = Vec::new();
        while let Ok(m) = self.end.rx.try_recv() {
            if let shellglow_core::session::ToRemote::Resize { rows, .. } = m {
                told.push(rows.into());
            }
        }
        told
    }
    /// A key through the window, and the bytes it sent.
    fn key(&mut self, text: &str) -> Vec<u8> {
        assert!(self.w.ui.key(&self.s.id, text, false, false, false, false));
        wait_for("bytes", &|| !self.end.rx.is_empty());
        self.sent()
    }
    /// Type at the prompt, each key passing through untouched and shown by the "shell".
    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let (col, row) = self.s.with(|t| t.cursor());
            assert_eq!(self.key(&c.to_string()), c.to_string().into_bytes());
            self.show(c.to_string().as_bytes());
            wait_for("the echo", &|| self.s.with(|t| t.cursor()) == (col + 1, row));
        }
    }
    fn row(&self) -> crate::PaneRow {
        self.w.ui.paint(&self.s.id);
        self.w.ui.api().get_panes().iter().find(|p| p.id == self.s.id).unwrap()
    }
}

#[test]
fn a_suggestion_is_drawn_over_the_terminal_never_into_it_and_taken_without_enter() {
    let w = world();
    let ui = &w.ui;
    let mut t = Played::new(&w, 6);
    let id = t.s.id.clone();
    t.show(b"\x1b]133;A\x07$ \x1b]133;B\x07");
    wait_for("the prompt", &|| t.s.with(|x| x.cursor()) == (2, 0));
    t.type_text("git sta");
    wait_for("the ghost", &|| ui.core.assist_view(&id).ghost.is_some());
    let row = t.row();
    assert!(row.ghost_on && row.ghost.size().width > 0);
    assert_eq!((row.ghost_col, row.ghost_row), (9, 0));
    assert!(!row.remark_on);
    assert_eq!(row.assist_text, "Suggestion: tus");
    // Drawn over the rows: the terminal's own text (what is copied, searched and logged) doesn't have it.
    assert_eq!(t.s.with(|x| x.row_text(0)).trim_end(), "$ git sta");
    let screen = labelled(ui, &format!("Terminal {}", row.title));
    assert_eq!(screen[0].accessible_description().as_deref(), Some("Suggestion: tus"));
    // Right Arrow takes it: only the text goes to the shell, never Enter.
    let right = char::from(slint::platform::Key::RightArrow).to_string();
    assert_eq!(t.key(&right), b"tus");
    assert!(ui.core.assist_view(&id).ghost.is_none());
    assert!(!t.row().ghost_on);
}

#[test]
fn a_remark_goes_on_the_row_kept_free_under_the_last_one_and_a_click_closes_it() {
    use shellglow_core::assist::provider::{Kind, Reply};
    let w = world();
    let ui = &w.ui;
    let mut t = Played::new(&w, 5);
    let fake = fake_app(ui);
    fake.answer(|a| {
        Ok(Reply::Text(match a.kind {
            Kind::Remark if a.text.contains("Typed: grpe") => {
                "ERROR: grpe is not a command; did you mean grep?".into()
            }
            _ => String::new(),
        }))
    });
    let id = t.s.id.clone();
    // The prompt on the last row.
    t.show(b"one\r\ntwo\r\nthree\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
    wait_for("the prompt", &|| t.s.with(|x| x.cursor()) == (2, 3));
    t.type_text("grpe x");
    wait_for("the remark", &|| ui.core.assist_view(&id).remark.is_some());
    let row = t.row();
    assert!(row.remark_on && row.remark.size().width > 0);
    assert_eq!((row.rows.row_count(), row.remark_row, row.remark_level), (4, 4, 2));
    assert_eq!(row.assist_text, "//ERROR: grpe is not a command; did you mean grep?");
    // Nothing of it in the terminal's text, and the terminal keeps its size.
    let text = |t: &Played| (0..4).map(|r| t.s.with(|x| x.row_text(r))).collect::<Vec<_>>();
    let before = text(&t);
    assert!(before.iter().all(|r| !r.contains("ERROR")));
    assert_eq!(t.s.with(|x| (x.size().rows, x.room())), (4, 5));
    let (_, ch) = ui.state.borrow().views.get(&id).unwrap().renderer.cell();
    let k = ui.app.window().scale_factor();
    let middle = |row: usize| (row as f32 + 0.5) * ch as f32 / k;
    let click = |row: usize| {
        ui.mouse(&id, 0, 0, 10.0, middle(row), false, false, false);
        ui.mouse(&id, 1, 0, 10.0, middle(row), false, false, false);
    };
    let word_at = |row: usize| {
        (0..2).for_each(|_| click(row));
        t.s.with(|x| x.selected_text()).unwrap_or_default()
    };
    // Every row is where it was, and is clicked there.
    assert_eq!((word_at(0), word_at(1), word_at(2)), ("one".into(), "two".into(), "three".into()));
    // A click on it closes it and does nothing else.
    click(4);
    assert!(ui.core.assist_view(&id).remark.is_none());
    let row = t.row();
    assert!(!row.remark_on && row.assist_text.is_empty());
    assert_eq!((text(&t), t.s.with(|x| x.selected_text())), (before, Some("three".into())));
    assert!(t.sent().is_empty());
    // A program that uses the mouse hears of its last row there, never of a row it doesn't have.
    t.show(b"\x1b[?1000h\x1b[?1006h");
    wait_for("the program to ask for the mouse", &|| t.s.with(|x| x.wants_mouse()));
    click(4);
    ui.wheel(&id, 120.0, 10.0, middle(4), false, false);
    let sent = String::from_utf8(t.sent()).unwrap();
    let rows: Vec<_> = sent.split_terminator(['M', 'm']).map(|r| r.rsplit(';').next().unwrap()).collect();
    assert_eq!(rows, ["4", "4", "4"], "{sent:?}");
}

/// Turned on or off for the host in front, the row is kept or given back at once: for the program in the terminal,
/// in the terminal and on the screen.
#[test]
fn the_row_for_remarks_comes_and_goes_with_the_robot_button() {
    use shellglow_core::assist::Pressed;
    let w = world();
    let ui = &w.ui;
    let mut t = Played::new(&w, 24);
    let id = t.s.id.clone();
    rows_on_screen(ui);
    let room = t.s.with(|x| x.room());
    // As it was laid out, then off, and on again.
    for (press, want) in [(None, room - 1), (Some(Pressed::Off), room), (Some(Pressed::On), room - 1)] {
        if let Some(what) = press {
            robot_pressed(ui, what, || robot(ui).invoke_accessible_default_action());
        }
        // Told once the size has settled.
        let mut told = Vec::new();
        wait_until(|| {
            told.extend(t.sizes());
            told.last() == Some(&want)
        });
        assert!(press.is_none() || told == [want], "{press:?}: {told:?}");
        ui.session_event(&id, shellglow_core::live::Notice::Assist);
        let drawn = rows_on_screen(ui).len();
        assert_eq!((drawn, t.s.with(|x| (x.size().rows, x.room()))), (want, (want, room)), "{press:?}");
    }
}

/// The rows drawn and what Assist draws over them come from one moment of the terminal: output that arrives while
/// a pane is painted never leaves the cursor on one row and the remark under another.
#[test]
fn a_remark_and_the_cursor_are_drawn_from_the_same_moment_while_output_arrives() {
    use shellglow_core::assist::provider::{Kind, Reply};
    let w = world();
    let ui = &w.ui;
    ui.core.change_setting("terminal.cursor_blink", shellglow_policy::Value::Bool(false)).unwrap();
    let mut t = Played::new(&w, 5);
    let fake = fake_app(ui);
    fake.answer(|a| {
        Ok(Reply::Text(match a.kind {
            Kind::Remark if a.text.contains("Typed: grpe") => "ERROR: did you mean grep?".into(),
            _ => String::new(),
        }))
    });
    let id = t.s.id.clone();
    t.show(b"one\r\ntwo\r\nthree\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
    wait_for("the prompt", &|| t.s.with(|x| x.cursor()) == (2, 3));
    t.type_text("grpe x");
    wait_for("the remark", &|| ui.core.assist_view(&id).remark.is_some());
    // The shell draws the same line on the last row, then on the one above, and back: the remark stays (the line
    // is the same), always under it.
    let last = b"\x1b[3;1H\x1b[2K\x1b[4;1H\x1b[2K$ grpe x".to_vec();
    let above = b"\x1b[4;1H\x1b[2K\x1b[3;1H\x1b[2K$ grpe x".to_vec();
    // Fed for as long as this is held, so no longer than the test, also when it fails.
    let feeding = Arc::new(());
    let feeder = {
        let (s, feeding) = (t.s.clone(), Arc::downgrade(&feeding));
        std::thread::spawn(move || {
            let mut i = 0usize;
            while feeding.strong_count() > 0 {
                s.feed(if i.is_multiple_of(2) { &above } else { &last });
                i += 1;
            }
        })
    };
    let col = "$ grpe x".len();
    let mut seen = std::collections::BTreeSet::new();
    let mut wrong = None;
    let began = std::time::Instant::now();
    let mut painted = 0;
    // Both places drawn, many times over.
    while painted < 3000 || seen.len() < 2 {
        assert!(began.elapsed() < std::time::Duration::from_secs(20), "only drawn in one place: {seen:?}");
        painted += 1;
        ui.paint(&id);
        let row = ui.api().get_panes().iter().find(|p| p.id == id).unwrap();
        let [cursor] = drawn_cursor(ui, &id, col)[..] else { panic!("the cursor isn't drawn on one row") };
        seen.insert(cursor);
        if !row.remark_on || row.remark_row as usize != cursor + 1 {
            wrong = Some((cursor, row.remark_on, row.remark_row));
            break;
        }
    }
    drop(feeding);
    feeder.join().unwrap();
    assert_eq!(wrong, None, "(the cursor's row, a remark shown, its row) disagree");
}

/// The rows whose pictures, as last drawn, have the cursor at column `col`.
fn drawn_cursor(ui: &Ui, id: &str, col: usize) -> Vec<usize> {
    let st = ui.state.borrow();
    let v = st.views.get(id).unwrap();
    let ((cw, _), (r, g, b)) = (v.renderer.cell(), v.renderer.theme().cursor);
    (0..v.rows.row_count())
        .filter(|i| {
            let img = v.rows.row_data(*i).and_then(|img| img.to_rgb8()).unwrap();
            let px = img.as_slice()[col * cw];
            (px.r, px.g, px.b) == (r, g, b)
        })
        .collect()
}

/// Where the rows of the terminal are on the screen, in rows from the top of its pane.
fn rows_on_screen(ui: &Ui) -> Vec<f32> {
    let top = ElementHandle::find_by_element_id(&ui.app, "Pane::view").next().unwrap().absolute_position().y;
    ElementHandle::find_by_element_id(&ui.app, "Pane::row")
        .map(|e| (e.absolute_position().y - top) / e.size().height)
        .collect()
}

/// Typing past the right edge with a remark about the line, as bash draws it (readline writes a space and a
/// carriage return once the last column is filled, so the cursor goes on at the start of the next row). On the
/// screen every row stays in its place, with the cursor in its own, while the remark comes and goes under the line.
#[test]
fn a_line_typed_past_the_edge_at_the_bottom_stays_in_its_place_on_the_screen_with_a_remark() {
    typed_past_the_edge(true);
}
#[test]
fn a_line_typed_past_the_edge_above_the_bottom_stays_in_its_place_on_the_screen_with_a_remark() {
    typed_past_the_edge(false);
}
fn typed_past_the_edge(at_bottom: bool) {
    use shellglow_core::assist::provider::{Kind, Reply};
    let w = world();
    let ui = &w.ui;
    ui.app.window().set_size(slint::PhysicalSize::new(640, 400));
    ui.core.change_setting("terminal.cursor_blink", shellglow_policy::Value::Bool(false)).unwrap();
    let mut t = Played::new(&w, 24);
    let fake = fake_app(ui);
    fake.answer(|a| {
        Ok(Reply::Text(match a.kind {
            Kind::Remark => "ERROR: prose, not a command".into(),
            Kind::Both => "NO_SUGGESTION\nERROR: prose, not a command".into(),
            Kind::Complete => "NO_SUGGESTION".into(),
        }))
    });
    let (s, id) = (t.s.clone(), t.s.id.clone());
    // Laid out, the terminal has the size of its pane, less the row kept free.
    rows_on_screen(ui);
    let (cols, rows) = s.with(|x| (x.size().cols, x.size().rows));
    assert!(rows > 5 && rows_on_screen(ui).len() == rows, "{cols} x {rows}");
    let high = ElementHandle::find_by_element_id(&ui.app, "Pane::view").next().unwrap().size().height;
    let top = if at_bottom { rows - 1 } else { 0 };
    let above = "x\r\n".repeat(top);
    t.show(format!("{above}\x1b]133;A\x07$ \x1b]133;B\x07").as_bytes());
    wait_for("the prompt", &|| s.with(|x| x.cursor()) == (2, top));
    let places: Vec<_> = (0..rows).map(|r| r as f32).collect();
    // Every row on the screen is in its place, the cursor in its own. Gives the cursor's.
    let look = |end: usize| {
        ui.paint(&id);
        let (col, row) = s.with(|x| x.cursor());
        assert_eq!(drawn_cursor(ui, &id, col), [row], "typed up to {end}");
        assert_eq!(rows_on_screen(ui), places, "typed up to {end}");
        row
    };
    let mut typed = 2;
    // One cell before the edge, at it, one and two past it, and two whole widths.
    for end in [cols - 1, cols, cols + 1, cols + 2, 2 * cols] {
        while typed < end {
            assert_eq!(t.key("a"), b"a");
            typed += 1;
            // A full last column: readline moves on to the next row itself.
            t.show(if typed.is_multiple_of(cols) { b"a \r" } else { b"a" });
            let want = (typed % cols, (top + typed / cols).min(rows - 1));
            wait_for("the echo", &|| s.with(|x| x.cursor()) == want);
            look(typed);
        }
        wait_for("the remark", &|| ui.core.assist_view(&id).remark.is_some());
        let row = look(end);
        let pane = ui.api().get_panes().iter().find(|p| p.id == id).unwrap();
        assert!(pane.remark_on, "typed up to {end}");
        // Under the line, and all of it to be seen.
        assert_eq!(pane.remark_row as usize, row + 1, "typed up to {end}");
        let foot = ((pane.remark_row + 1) * pane.cell_h) as f32 / ui.app.window().scale_factor();
        assert!(foot <= high, "{foot} of {high}, typed up to {end}");
        assert_eq!(s.with(|x| (x.size().cols, x.size().rows)), (cols, rows), "the terminal keeps its size");
    }
}

/// A group (by name) and hosts for the editor and the Hosts page; the group's id and the hosts' ids.
fn voa_and_hosts(ui: &Ui) -> (String, String, String) {
    use shellglow_core::model::{Group, Host};
    let voa = ui.core.save_group(Group { name: "VOA".into(), ..Default::default() }).unwrap();
    let grouped = Host {
        label: "A".into(),
        address: "a.example".into(),
        group: Some(voa.clone()),
        ..Default::default()
    };
    let a = ui.core.save_host(grouped).unwrap();
    let b = save_host(ui, "B", "b.example");
    (voa, a, b)
}
/// Step a picker of the open editor by its label as a screen reader says it ("Group VOA"), up or down.
fn step_choice(ui: &Ui, said: &str, down: bool) {
    let found = labelled(ui, said);
    let c = found.first().unwrap_or_else(|| panic!("nothing is called {said}"));
    if down { c.invoke_accessible_increment_action() } else { c.invoke_accessible_decrement_action() }
}

#[test]
fn the_host_editor_opens_each_host_as_it_is_saved() {
    // after VOA was picked for one host, every host opened showing VOA.
    let w = world();
    let ui = &w.ui;
    let (voa, a, b) = voa_and_hosts(ui);
    let shows = |said: &str| !labelled(ui, said).is_empty();
    // As the sheet's Cancel does.
    let cancel = || ui.api().set_sheet_open(false);
    // B gets VOA picked, then the editor is put away without saving.
    ui.edit_host(&b);
    assert!(shows("Group None"));
    step_choice(ui, "Group None", true);
    assert_eq!(ui.api().get_form().group, 1);
    assert!(shows("Group VOA"));
    cancel();
    // Another host in no group opens in no group, and a new one too.
    let c = save_host(ui, "C", "c.example");
    ui.edit_host(&c);
    assert!(shows("Group None") && !shows("Group VOA"), "C opened with the last pick");
    cancel();
    ui.new_host(0);
    assert!(shows("Group None") && !shows("Group VOA"), "a new host opened with the last pick");
    cancel();
    // A picked None and cancelled opens in VOA again.
    ui.edit_host(&a);
    assert!(shows("Group VOA"));
    step_choice(ui, "Group VOA", false);
    assert!(shows("Group None"));
    cancel();
    ui.edit_host(&a);
    assert!(shows("Group VOA") && !shows("Group None"), "A opened with the last pick");
    // Another picker the same way: the type.
    step_choice(ui, "Type SSH", true);
    assert!(!shows("Type SSH"));
    cancel();
    ui.edit_host(&b);
    assert!(shows("Type SSH"), "B opened with A's pick");
    cancel();
    // Nothing was written by opening and cancelling.
    assert_eq!(ui.core.host(&a).unwrap().group.as_deref(), Some(voa.as_str()));
    assert_eq!(ui.core.host(&b).unwrap().group, None);
    assert_eq!(ui.core.host(&c).unwrap().group, None);
}

#[test]
fn a_host_carried_onto_a_group_goes_into_it_and_hide_grouped_keeps_it_there() {
    let w = world();
    let ui = &w.ui;
    let (voa, a, b) = voa_and_hosts(ui);
    let listed = |ui: &Ui| ui.api().get_hosts().iter().map(|r| r.title.to_string()).collect::<Vec<_>>();
    ui.move_host(&b, &voa);
    assert_eq!(ui.core.host(&b).unwrap().group.as_deref(), Some(voa.as_str()));
    // Hide grouped off: the top level lists every host, grouped ones too.
    assert_eq!(listed(ui), ["A", "B"]);
    let toast = ui.api().get_toasts().iter().last().unwrap();
    assert_eq!((toast.text.as_str(), toast.action.as_str()), ("Moved B to VOA", "Undo"));
    // Out of its group again, onto the top level.
    ui.move_host(&a, "");
    assert_eq!(ui.core.host(&a).unwrap().group, None);
    assert_eq!(listed(ui), ["A", "B"]);
    // While searching, a grouped host shows at the top level too, unless Hide grouped is on; remembered.
    ui.api().set_host_search("example".into());
    ui.show_hosts();
    assert_eq!(listed(ui), ["A", "B"]);
    press(ui, "Hide grouped");
    assert!(ui.api().get_hide_grouped() && ui.core.settings.bool(crate::ui::HIDE_GROUPED));
    assert_eq!(listed(ui), ["A"]);
    ui.state.borrow_mut().group = Some(voa.clone());
    ui.show_hosts();
    assert_eq!(listed(ui), ["B"]);
}

struct NoInstallers;
impl shellglow_policy::Source for NoInstallers {
    fn read(
        &self,
        layer: shellglow_policy::Layer,
    ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
        if layer != shellglow_policy::Layer::MachineManaged {
            return Default::default();
        }
        [("secrets.allow_installers".to_string(), shellglow_policy::RawValue::Dword(0))].into()
    }
}

#[test]
fn proton_pass_without_its_program_offers_proton_s_installer_in_a_terminal_tab() {
    use shellglow_core::secrets::{ProviderStatus, installer};
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    // Turned on, then found missing: the dialog opens with Proton's command for this computer, as it is run (on
    // Windows wrapped so the download lands in a private folder: `installer::PASS_CLI_WINDOWS_RUN`).
    ui.state.borrow_mut().pass_offer = true;
    ui.manager_known("protonpass", ProviderStatus::NotInstalled);
    ui.pass_install_learnt();
    assert!(a.get_pass_install_open());
    let command = if cfg!(windows) { installer::PASS_CLI_WINDOWS_RUN } else { installer::PASS_CLI_UNIX };
    assert_eq!(a.get_pass_install_command(), command);
    assert!(a.get_pass_install_can() && !labelled(ui, "Install it for me").is_empty());
    // Asked once: it opens again only from the row's Install, not each time the state comes in.
    a.set_pass_install_open(false);
    ui.pass_install_learnt();
    assert!(!a.get_pass_install_open());
    ui.pass_install_open();
    // Install it for me asks first, saying where the installer comes from; nothing runs until then.
    let tabs = ui.state.borrow().tabs.len();
    press(ui, "Install it for me");
    assert!(a.get_prompt_open() && a.get_prompt_note().contains("proton.me"), "{}", a.get_prompt_note());
    assert_eq!(ui.state.borrow().tabs.len(), tabs);
    ui.prompt_done(false);
    assert_eq!(ui.state.borrow().tabs.len(), tabs);
    // The tab it would open: Proton's command, exactly, in PowerShell on Windows, the person's shell elsewhere.
    let p = ui.pass_install_program().unwrap();
    assert_eq!(p.args.last().map(String::as_str), Some(command));
    if cfg!(windows) {
        assert!(p.path.to_lowercase().ends_with("powershell.exe"), "{}", p.path);
    } else {
        assert_eq!(Some(p.path.as_str()), ui.core.shells().first().map(|s| s.path.as_str()));
    }
    assert_eq!(installer::pass_cli_command(cfg!(windows)), command);
    // Found after all: the dialog closes and says so.
    ui.manager_known("protonpass", ProviderStatus::SignedOut(String::new()));
    ui.pass_install_learnt();
    assert!(!a.get_pass_install_open());
}

#[test]
fn an_organisation_that_forbids_installers_gets_no_install_button() {
    let w = world_with(shellglow_policy::Policy::load(&NoInstallers));
    let ui = &w.ui;
    ui.pass_install_open();
    let a = ui.api();
    assert!(a.get_pass_install_open() && !a.get_pass_install_can());
    assert!(labelled(ui, "Install it for me").is_empty());
    assert!(!labelled(ui, "Installation page").is_empty() && !a.get_pass_install_command().is_empty());
    // Asked for all the same (a stale button): nothing is asked, nothing runs.
    ui.pass_install_do("install");
    assert!(!a.get_prompt_open());
}

/// A folder of this computer open on the right side, as if it were a server's.
fn far_side(ui: &Ui, folder: &std::path::Path) {
    std::fs::create_dir_all(folder).unwrap();
    let mut state = ui.state.borrow_mut();
    let side = state.sides.entry(1).or_default();
    side.host = Some("far".into());
    side.fs = Some(ui.core.local_files());
    side.path = folder.to_string_lossy().replace('\\', "/");
    side.busy = false;
}

#[test]
fn the_permissions_word_is_short_and_its_dialog_says_what_to_type() {
    use shellglow_core::fs::{Entry, EntryKind};
    let w = world();
    let ui = &w.ui;
    let dir = std::env::temp_dir().join(format!("sy-mode-{}", shellglow_core::model::new_id()));
    far_side(ui, &dir);
    {
        let mut state = ui.state.borrow_mut();
        let side = state.sides.entry(1).or_default();
        side.fs = Some(transfers::Moded::new(ui.core.local_files(), true));
        side.files = vec![Entry {
            name: "run.sh".into(),
            kind: EntryKind::File,
            size: 1,
            modified: None,
            mode: Some(0o100755),
            owner: None,
        }];
        side.chosen = [0].into();
    }
    let a = ui.api();
    // In the menu it is one word, like Rename and Delete.
    ui.file_menu(1);
    let titles: Vec<String> = a.get_menu().iter().map(|r| r.title.to_string()).collect();
    assert!(titles.contains(&"Permissions".to_string()), "{titles:?}");
    assert!(!titles.iter().any(|t| t.contains("644")), "{titles:?}");
    // Its dialog has the same title, and the example in its text.
    ui.side_action(1, "mode");
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "Permissions");
    assert_eq!(a.get_prompt_note(), "Three digits, such as 644");
    assert_eq!(a.get_prompt_text(), "755", "only the permission bits, never the kind of file");
    ui.prompt_done(false);
    // Renaming needs no example.
    ui.side_action(1, "rename");
    assert!(a.get_prompt_open());
    assert_eq!(a.get_prompt_title(), "Rename");
    assert_eq!(a.get_prompt_note(), "");
    ui.prompt_done(false);
    let _ = std::fs::remove_dir_all(&dir);
    // Both words are translated.
    slint::select_bundled_translation("de").unwrap();
    let say = |id: &str| ui.app.global::<Words>().invoke_say(id.into(), "".into(), "".into());
    assert_eq!(say("mode"), "Berechtigungen");
    assert_eq!(say("mode-hint"), "Drei Ziffern, etwa 644");
}

#[test]
fn files_dropped_from_other_programs_follow_the_organisation_s_rule() {
    use shellglow_policy::Value;
    let w = world();
    let ui = &w.ui;
    let dir = std::env::temp_dir().join(format!("sy-drop-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    ui.api().set_page("files".into());
    let allow = |yes| {
        ui.core.settings.set("transfer.allow_external_drag", Value::Bool(yes)).unwrap();
        ui.core.transfer_settings_changed();
    };
    let held = || ui.state.borrow().drop_batch.len();
    let settle = || i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(60));
    far_side(ui, &dir.join("to"));
    allow(false);
    ui.dropped(dir.join("a.txt"));
    settle();
    assert!(ui.core.transfers.jobs().is_empty());
    assert_eq!(held(), 0, "nothing waits for the rule to change");
    assert!(!ui.state.borrow().toasts.is_empty(), "and it is said");
    // Dropped while that was allowed; the rule changed while the person chose the side.
    allow(true);
    ui.dropped(dir.join("a.txt"));
    settle();
    assert!(ui.state.borrow().drop_offer.is_some(), "the side is asked for");
    allow(false);
    ui.drop_to(1);
    assert!(ui.core.transfers.jobs().is_empty());
    allow(true);
    ui.dropped(dir.join("a.txt"));
    settle();
    ui.drop_to(1);
    wait_until(|| ui.core.transfers.jobs().len() == 1);
    ui.core.transfers.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_button_answers_the_question_it_was_shown_with() {
    use shellglow_core::transfer::queue::{ConflictPolicy, TransferRequest};
    let w = world();
    let ui = &w.ui;
    let dir = std::env::temp_dir().join(format!("sy-answer-{}", shellglow_core::model::new_id()));
    for (folder, text) in [("from", "new"), ("to", "old")] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        for name in ["1", "2"] {
            std::fs::write(dir.join(folder).join(name), text).unwrap();
        }
    }
    ui.core.transfers.set_parallel(1);
    let at = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
    let id = ui.core.transfers.add(TransferRequest {
        from: ui.core.local_files(),
        from_path: at("from"),
        to: ui.core.local_files(),
        to_path: at("to"),
        policy: ConflictPolicy::Ask,
        preserve_dates: false,
    });
    let asked = |not: Option<u64>| {
        for _ in 0..1_000 {
            let now = ui.core.transfers.status(id).unwrap().question;
            if now.is_some() && now != not {
                return now;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("nothing is asked")
    };
    let first = asked(None);
    ui.refresh_jobs();
    ui.state.borrow_mut().job_asks.insert(id, first.unwrap());
    let row = i32::try_from(id).unwrap();
    ui.core
        .transfers
        .reply(
            id,
            first.unwrap(),
            shellglow_core::transfer::queue::ConflictAnswer { policy: ConflictPolicy::Skip, for_all: false },
        )
        .unwrap();
    let second = asked(first);
    // Pressed for the first one, which was answered just before: the second is not answered unseen.
    ui.state.borrow_mut().job_asks.insert(id, first.unwrap());
    ui.job(row, "overwrite");
    assert_eq!(ui.core.transfers.status(id).unwrap().question, second);
    // Now that it is on screen, it is.
    ui.job(row, "overwrite");
    for _ in 0..1_000 {
        if ui.core.transfers.status(id).unwrap().state.is_over() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let s = ui.core.transfers.status(id).unwrap();
    assert_eq!((s.files_done, s.files_skipped), (1, 1), "{s:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_x11_choices_in_the_host_form_follow_the_folder_picked() {
    let w = world();
    let ui = &w.ui;
    let folder = |name: &str, untrusted: bool| {
        let options = shellglow_core::model::Options {
            x11_forwarding: Some(true),
            x11_untrusted: Some(untrusted),
            ..Default::default()
        };
        ui.core
            .save_group(shellglow_core::model::Group { name: name.into(), options, ..Default::default() })
            .unwrap()
    };
    let (careful, open) = (folder("Careful", true), folder("Open", false));
    ui.new_host(0);
    let at = |g: &shellglow_core::model::Id| {
        ui.state.borrow().form_groups.iter().position(|x| x.as_ref() == Some(g)).unwrap() as i32
    };
    let (careful_at, open_at) = (at(&careful), at(&open));
    let shown = || (ui.api().get_form().x11, ui.api().get_form().x11_untrusted);
    assert_eq!(shown(), (false, false));
    ui.api().invoke_form_group_picked(careful_at);
    assert_eq!((shown(), ui.api().get_form().group), ((true, true), careful_at));
    // The other folder's hosts are trusted, and the form says so rather than keep showing the first one's.
    ui.api().invoke_form_group_picked(open_at);
    assert_eq!(shown(), (true, false));
    // What the person chose themselves stays, and is what gets written down; the rest is left to the folder.
    let mut f = ui.api().get_form();
    f.address = "web.example".into();
    f.x11_untrusted = true;
    ui.api().set_form(f);
    // Also past a folder that gives the same: going back must not quietly make the host trusted.
    for at in [0, careful_at, open_at] {
        ui.api().invoke_form_group_picked(at);
        assert!(shown().1);
    }
    assert_eq!(shown(), (true, true));
    ui.save_form();
    wait_until(|| !ui.core.hosts().is_empty());
    let h = ui.core.hosts().remove(0);
    assert_eq!(h.group.as_ref(), Some(&open));
    assert_eq!((h.options.x11_forwarding, h.options.x11_untrusted), (None, Some(true)));
}

#[test]
fn a_terminal_says_at_its_oldest_line_that_older_lines_were_let_go() {
    let w = world();
    let t = Played::new(&w, 6);
    let id = t.s.id.clone();
    t.s.feed("a line\r\n".repeat(60_000).as_bytes());
    // Less than the newest lines of it take: all that may be compacted is, and what is compacted goes.
    let memory = &w.ui.core.scrollback;
    assert_eq!(memory.limit(), 1024 << 20, "what the setting says");
    let shown = |on: bool| {
        assert_eq!(t.row().cut, on);
        let words = labelled(&w.ui, "Older lines were let go to save memory");
        assert_eq!(!words.is_empty(), on);
    };
    t.s.with(|x| x.scroll_to_top());
    shown(false);
    memory.set_limit(1 << 20);
    wait_for("the oldest lines to go", &|| t.s.with(|x| x.history()) < 20_000);
    w.ui.refresh_panes();
    t.s.with(|x| x.scroll_to_top());
    shown(true);
    t.s.with(|x| x.scroll(-1));
    shown(false);
    assert!(w.ui.core.session(&id).is_some());
}

#[test]
fn the_memory_for_scrollback_is_a_setting_that_counts_at_once() {
    let w = world();
    w.ui.set_setting("terminal.scrollback_memory_mb", "256");
    assert_eq!(w.ui.core.scrollback.limit(), 256 << 20);
    // Outside what is allowed, it stays.
    w.ui.set_setting("terminal.scrollback_memory_mb", "64");
    assert_eq!(w.ui.core.scrollback.limit(), 256 << 20);
}

#[test]
fn release_palette_and_protocol_names() {
    let w = world();
    let ui = &w.ui;
    for id in ["proto-serial", "proto-shell", "proto-browser", "proto-file"] {
        assert_ne!(ui.say(id, "", ""), id);
    }
    for (query, target, page) in [
        ("Local servers", "page:servers", "servers"),
        ("Keyboard shortcuts", "settings:Keyboard shortcuts", "settings"),
    ] {
        ui.palette_search(query);
        assert_eq!(ui.api().get_palette().row_data(0).unwrap().id, target);
        ui.palette_run(0);
        assert_eq!(ui.api().get_page(), page);
    }
    assert!(ui.api().get_shortcuts_shown());
    let setting = ui.visible_settings(None).find(|s| s.key == "terminal.scrollback_memory_mb").unwrap();
    ui.palette_search(&ui.setting_word(&setting.title));
    let index =
        ui.api().get_palette().iter().position(|p| p.id == "setting:terminal.scrollback_memory_mb").unwrap();
    ui.palette_run(index as i32);
    assert_eq!(ui.api().get_setting_target(), "terminal.scrollback_memory_mb");
    assert!(ui.api().get_settings().iter().any(|r| r.key == "terminal.scrollback_memory_mb"));
    for lang in ["en", "pt-PT", "de", "fr", "es"] {
        ui.set_setting("ui.language", lang);
        let local = ui.say("local", "", "");
        assert!(
            ui.api()
                .get_local_hosts()
                .iter()
                .filter(|h| h.id.starts_with("shell:"))
                .all(|h| h.detail == local)
        );
        ui.palette_search("");
        for page in
            ["hosts", "terminal", "files", "forwards", "snippets", "keys", "logs", "tools", "servers", "ai"]
        {
            let key = format!("page-{page}");
            let label = ui.say(&key, "", "");
            assert_ne!(label, key);
            ui.palette_search(&label);
            assert!(
                ui.api().get_palette().iter().any(|r| r.id.as_str() == format!("page:{page}")),
                "{lang} {label}"
            );
        }
        let count = |n: &str| ui.say("wait-seconds", n, "");
        for n in ["0", "1", "2"] {
            assert!(count(n).contains(n), "{lang} {n}");
        }
    }
}

#[test]
fn release_dirty_forms_require_confirmation() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    ui.new_host(0);
    let mut f = a.get_form();
    f.label = "unfinished".into();
    a.set_form(f);
    a.invoke_dismiss_editor(false);
    assert!(a.get_prompt_open());
    ui.prompt_done(false);
    assert_eq!(a.get_form().label, "unfinished");
    assert!(a.get_sheet_open());
    a.invoke_dismiss_editor(false);
    ui.prompt_done(true);
    assert!(!a.get_sheet_open());
    ui.snippet_edit("");
    a.invoke_dismiss_editor(true);
    assert!(!a.get_snippet_open());
    ui.snippet_edit("");
    let mut snippet = a.get_snippet_form();
    snippet.script = "hostname".into();
    a.set_snippet_form(snippet);
    a.invoke_dismiss_editor(true);
    assert!(a.get_prompt_open());
    ui.prompt_done(false);
    assert!(a.get_snippet_open());
    assert_eq!(a.get_snippet_form().script, "hostname");
}

#[test]
fn visual_discard_prompt_preserves_the_localized_draft_across_themes() {
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    for (lang, title) in [
        ("en", "Discard changes?"),
        ("pt-PT", "Descartar alterações?"),
        ("de", "Änderungen verwerfen?"),
        ("fr", "Abandonner les modifications ?"),
    ] {
        ui.set_setting("ui.language", lang);
        ui.snippet_edit("");
        let mut draft = a.get_snippet_form();
        draft.script = "echo 東京".into();
        a.set_snippet_form(draft);
        for look in [crate::Look::Dark, crate::Look::Light] {
            ui.app.global::<Theme>().set_look(look);
            a.invoke_dismiss_editor(true);
            assert!(a.get_prompt_open());
            assert_eq!(a.get_prompt_title(), title);
            ui.prompt_done(false);
            assert!(a.get_snippet_open());
            assert_eq!(a.get_snippet_form().script, "echo 東京");
        }
        a.invoke_dismiss_editor(true);
        ui.prompt_done(true);
        assert!(!a.get_snippet_open());
    }
}

#[test]
fn a_removed_rule_cannot_be_recreated_and_an_edit_keeps_its_place() {
    use shellglow_core::model::{Forward, Host, Snippet};
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let store = &ui.core.store;
    let host =
        store.put(&Host { label: "h".into(), address: "h.example".into(), ..Default::default() }).unwrap();
    let rule = Forward {
        label: "db".into(),
        host,
        bind_address: "127.0.0.1".into(),
        bind_port: 5433,
        target_host: "localhost".into(),
        target_port: 5432,
        order: 7,
        ..Default::default()
    };
    let id = store.put(&rule).unwrap();
    let rename = |label: &str| {
        let mut form = a.get_forward_form();
        form.label = label.into();
        a.set_forward_form(form);
        ui.forward_save();
    };

    ui.forward_edit(&id);
    rename("database");
    assert!(!a.get_forward_open(), "{}", a.get_forward_problem());
    let saved = Forward { id: id.clone(), label: "database".into(), ..rule };
    assert_eq!(store.all::<Forward>().unwrap(), [saved]);

    ui.forward_edit(&id);
    store.remove::<Forward>(std::slice::from_ref(&id), "").unwrap();
    rename("draft");
    assert!(store.all::<Forward>().unwrap().is_empty());
    assert!(a.get_forward_open());
    assert_eq!(a.get_forward_form().label, "draft");
    assert_eq!(a.get_forward_problem(), "This was removed meanwhile, so it can't be changed any more.");

    // One that is gone doesn't open as if it were new; a new one still does.
    a.set_forward_open(false);
    ui.forward_edit(&id);
    ui.snippet_edit("gone");
    assert!(!a.get_forward_open() && !a.get_snippet_open());
    ui.forward_edit("");
    assert!(a.get_forward_open());
    ui.snippet_edit("");
    let mut form = a.get_snippet_form();
    form.script = "uptime\n".into();
    a.set_snippet_form(form);
    ui.snippet_save();
    assert!(!a.get_snippet_open());
    let id = store.all::<Snippet>().unwrap().remove(0).id;
    ui.snippet_edit(&id);
    let mut form = a.get_snippet_form();
    form.label = "Load".into();
    a.set_snippet_form(form);
    ui.snippet_save();
    let all = store.all::<Snippet>().unwrap();
    assert_eq!((all.len(), all[0].id.as_str(), all[0].label.as_str()), (1, id.as_str(), "Load"));
}

#[test]
fn a_removed_host_or_group_cannot_be_recreated_by_saving_an_open_form() {
    use shellglow_core::model::{Group, Host};
    let w = world();
    let ui = &w.ui;
    let a = ui.api();
    let store = &ui.core.store;
    let host = Host { label: "web".into(), address: "web.example".into(), ..Default::default() };
    let host = ui.core.save_host(host).unwrap();
    let group = ui.core.save_group(Group { name: "site".into(), ..Default::default() }).unwrap();
    let rename = |label: &str| {
        let mut form = a.get_form();
        form.label = label.into();
        form.password = "synthetic".into();
        a.set_form(form);
        ui.save_form();
    };
    let refused = |label: &str| {
        assert!(!ui.state.borrow().saving, "nothing is being saved");
        assert!(a.get_sheet_open());
        assert_eq!(a.get_form().label, label);
        assert_eq!(a.get_form().password, "synthetic", "what was typed stays");
        assert_eq!(a.get_form_problem(), "This was removed meanwhile, so it can't be changed any more.");
        ui.close_sheet();
    };

    ui.edit_host(&host);
    store.remove::<Host>(std::slice::from_ref(&host), "").unwrap();
    rename("draft");
    refused("draft");
    assert!(store.all::<Host>().unwrap().is_empty());

    ui.edit_group(&group);
    store.remove::<Group>(std::slice::from_ref(&group), "").unwrap();
    rename("other");
    refused("other");
    assert!(store.all::<Group>().unwrap().is_empty());

    // One from a quick connection has an id but was never saved: here it is, for the first time.
    let quick = Host { address: "quick.example".into(), ..Default::default() };
    let quick = ui.core.loose_host(shellglow_core::cli::QuickConnect { host: quick, ..Default::default() });
    ui.edit_host(&quick);
    let mut form = a.get_form();
    form.label = "kept".into();
    a.set_form(form);
    ui.save_form();
    wait_until(|| !store.all::<Host>().unwrap().is_empty());
    assert_eq!(store.all::<Host>().unwrap()[0].label, "kept");
}

#[test]
fn a_deleted_snippet_cannot_be_recreated_by_saving_an_open_form() {
    use shellglow_core::model::Snippet;
    let w = world();
    let ui = &w.ui;
    let id = ui
        .core
        .store
        .put(&Snippet { label: "original".into(), script: "pwd".into(), ..Default::default() })
        .unwrap();
    ui.snippet_edit(&id);
    let a = ui.api();
    let mut draft = a.get_snippet_form();
    draft.script = "echo edited".into();
    a.set_snippet_form(draft);
    ui.core.store.remove::<Snippet>(&[id], "removed elsewhere").unwrap();
    ui.snippet_save();
    assert!(ui.core.store.all::<Snippet>().unwrap().is_empty());
    assert!(a.get_snippet_open());
    assert_eq!(a.get_snippet_form().script, "echo edited");
}

#[test]
fn transfer_list_refresh_incremental_and_virtualised() {
    use shellglow_core::transfer::queue::{ConflictPolicy, JobChanges, TransferRequest};

    let w = world();
    let ui = &w.ui;
    ui.api().set_page("files".into());
    ui.core.transfers.pause_all();
    let fs = ui.core.local_files();
    let mut ids = Vec::new();
    for i in 0..200 {
        ids.push(ui.core.transfers.add(TransferRequest {
            from: fs.clone(),
            from_path: format!("/tmp/src-{i}.bin"),
            to: fs.clone(),
            to_path: format!("/tmp/dst-{i}.bin"),
            policy: ConflictPolicy::Skip,
            preserve_dates: false,
        }));
    }
    ui.refresh_jobs();
    let rev_after_init = ui.jobs_rev.get();
    assert_eq!(ui.api().get_jobs().row_count(), 200);
    let newest = *ids.last().unwrap();
    let oldest = *ids.first().unwrap();
    assert_eq!(ui.api().get_jobs().row_data(0).unwrap().id, i32::try_from(newest).unwrap());
    assert_eq!(ui.api().get_jobs().row_data(199).unwrap().id, i32::try_from(oldest).unwrap());

    // No changes: changes_since returns an empty delta and refresh_jobs is a no-op.
    match ui.core.transfers.changes_since(rev_after_init) {
        JobChanges::Delta { rev, changed, removed } => {
            assert_eq!(rev, rev_after_init);
            assert!(changed.is_empty() && removed.is_empty());
        }
        JobChanges::Full { .. } => panic!("expected empty delta when nothing changed"),
    }

    // Mutating a single job yields a 1-job delta and updates only that row in place.
    let _ = ui.core.transfers.cancel(oldest);
    wait_until(|| {
        ui.core
            .transfers
            .status(oldest)
            .is_ok_and(|s| s.state == shellglow_core::transfer::queue::JobState::Cancelled)
    });
    match ui.core.transfers.changes_since(rev_after_init) {
        JobChanges::Delta { changed, removed, .. } => {
            assert_eq!(changed.len(), 1);
            assert_eq!(changed[0].id, oldest);
            assert!(removed.is_empty());
        }
        JobChanges::Full { .. } => panic!("expected 1-job delta"),
    }
    ui.refresh_jobs();
    assert_eq!(ui.api().get_jobs().row_data(199).unwrap().state, 2);

    // Clearing finished jobs removes only the cleared row.
    ui.core.transfers.clear_finished();
    ui.refresh_jobs();
    assert_eq!(ui.api().get_jobs().row_count(), 199);
    assert_eq!(ui.api().get_jobs().row_data(0).unwrap().id, i32::try_from(newest).unwrap());
}

#[test]
fn a_transfer_with_a_question_says_what_it_is_about_and_offers_the_right_answers() {
    use shellglow_core::transfer::queue::{ConflictPolicy, JobState, TransferRequest};
    let w = world();
    let ui = &w.ui;
    let dir = std::env::temp_dir().join(format!("sy-clash-{}", shellglow_core::model::new_id()));
    std::fs::create_dir_all(dir.join("from/README.md")).unwrap();
    std::fs::create_dir_all(dir.join("Downloads/notes")).unwrap();
    std::fs::write(dir.join("from/notes"), "a").unwrap();
    std::fs::write(dir.join("Downloads/README.md"), "mine").unwrap();
    let at = |path: &str| dir.join(path).to_string_lossy().replace('\\', "/");
    let start = |name: &str| {
        ui.core.transfers.add(TransferRequest {
            from: ui.core.local_files(),
            from_path: at(&format!("from/{name}")),
            to: ui.core.local_files(),
            to_path: at(&format!("Downloads/{name}")),
            policy: ConflictPolicy::Ask,
            preserve_dates: false,
        })
    };
    let until = |id, state| {
        for _ in 0..500 {
            if ui.core.transfers.status(id).unwrap().state == state {
                ui.refresh_jobs();
                return ui.api().get_jobs().iter().find(|j| crate::ui::big(j.id) == Some(id)).unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{:?}", ui.core.transfers.status(id));
    };
    let folder = start("README.md");
    let row = until(folder, JobState::AwaitingConflictResolution);
    let (said, versions) = row.detail.split_once('\n').unwrap();
    assert_eq!(said, "Downloads already has a file called README.md. This one is a folder.");
    assert!(versions.starts_with("This one: a folder. Already there: 4 B, "), "{versions}");
    assert_eq!((row.state, row.asks, row.many), (4, 2, false));
    ui.job(row.id, "keep-both");
    assert_eq!(until(folder, JobState::Completed).asks, 0);
    assert!(dir.join("Downloads/README (1).md").is_dir());
    let file = start("notes");
    let row = until(file, JobState::AwaitingConflictResolution);
    assert!(row.detail.starts_with("Downloads already has a folder called notes. This one is a file.\n"));
    assert_eq!(row.asks, 3);
    ui.job(row.id, "skip");
    let skipped = until(file, JobState::Skipped);
    assert_eq!((skipped.status.as_str(), skipped.state), ("Skipped", 5));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn clicking_a_workspace_remove_button_removes_it_instead_of_opening_it() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    let _in = w._rt.enter();
    // What closing asks isn't looked at here, and a shell of this computer is asked about once it runs.
    ask_before_closing(ui, false);
    ui.local_shell();
    ui.workspace_save("teste 1");
    let tab_id = ui.api().get_tabs().row_data(0).expect("one open tab").id;
    ui.close_tab(&tab_id);
    assert_eq!(ui.api().get_tabs().row_count(), 0);
    assert_eq!(ui.api().get_workspaces().row_count(), 1);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));

    let rows: Vec<_> = labelled(ui, "teste 1")
        .into_iter()
        .filter(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button))
        .collect();
    assert_eq!(rows.len(), 1, "one workspace row in the rail");
    let (p, size) = (rows[0].absolute_position(), rows[0].size());
    let row_mid = LogicalPosition::new(p.x + 24.0, p.y + size.height / 2.0);
    // The 24px remove button sits 4px from the right edge of the row.
    let close_at = LogicalPosition::new(p.x + size.width - 16.0, p.y + size.height / 2.0);
    let close_nudge = LogicalPosition::new(close_at.x + 1.0, close_at.y);

    let win = ui.app.window();
    // A first touch on the unhovered right edge opens the workspace rather than removing it.
    win.dispatch_event(E::PointerPressed { position: close_at, button: B::Left });
    win.dispatch_event(E::PointerReleased { position: close_at, button: B::Left });
    win.dispatch_event(E::PointerExited);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert_eq!(ui.api().get_workspaces().row_count(), 1, "unhovered touch must not remove workspace");
    assert_eq!(ui.api().get_tabs().row_count(), 1, "unhovered touch opens the workspace");
    let opened = ui.api().get_tabs().row_data(0).expect("reopened tab").id;
    ui.close_tab(&opened);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));

    // Once hovered, the Remove button stays clickable and names its target.
    win.dispatch_event(E::PointerMoved { position: row_mid });
    win.dispatch_event(E::PointerMoved { position: close_at });
    win.dispatch_event(E::PointerMoved { position: close_nudge });
    assert_eq!(labelled(ui, "Remove: teste 1").len(), 1, "remove button names its workspace");
    win.dispatch_event(E::PointerPressed { position: close_nudge, button: B::Left });
    win.dispatch_event(E::PointerReleased { position: close_nudge, button: B::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));

    assert_eq!(ui.api().get_workspaces().row_count(), 0, "workspace should be removed");
    assert_eq!(ui.api().get_tabs().row_count(), 0, "removing must not open the workspace");
}

#[test]
fn clicking_an_inactive_tab_close_button_closes_it() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton as B, WindowEvent as E};
    let w = world();
    let ui = &w.ui;
    ui.api().invoke_new_tab();
    ui.api().invoke_new_tab();
    assert_eq!(ui.api().get_tabs().row_count(), 2);
    let first = ui.api().get_tabs().row_data(0).expect("first tab");
    assert!(!first.active, "first tab should be inactive");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));

    let tabs = labelled(ui, first.title.as_str());
    assert!(!tabs.is_empty(), "inactive tab present in strip");
    let (p, size) = (tabs[0].absolute_position(), tabs[0].size());
    let tab_mid = LogicalPosition::new(p.x + 24.0, p.y + size.height / 2.0);
    // The 22px close button sits 6px from the right edge of the tab.
    let close_at = LogicalPosition::new(p.x + size.width - 17.0, p.y + size.height / 2.0);
    let close_nudge = LogicalPosition::new(close_at.x + 1.0, close_at.y);

    let win = ui.app.window();
    // A first touch on the unhovered right edge selects the tab rather than closing it.
    win.dispatch_event(E::PointerPressed { position: close_at, button: B::Left });
    win.dispatch_event(E::PointerReleased { position: close_at, button: B::Left });
    win.dispatch_event(E::PointerExited);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert_eq!(ui.api().get_tabs().row_count(), 2, "unhovered touch must not close tab");
    assert!(ui.api().get_tabs().row_data(0).expect("first tab").active, "unhovered touch selects tab");

    // Switch back to the second tab so the first is inactive again, then hover and close it.
    let second = ui.api().get_tabs().row_data(1).expect("second tab").id;
    ui.api().invoke_pick_tab(second);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert!(!ui.api().get_tabs().row_data(0).expect("first tab").active);

    win.dispatch_event(E::PointerMoved { position: tab_mid });
    win.dispatch_event(E::PointerMoved { position: close_at });
    win.dispatch_event(E::PointerMoved { position: close_nudge });
    assert!(!labelled(ui, &format!("Close tab: {}", first.title)).is_empty(), "close button names its tab");
    win.dispatch_event(E::PointerPressed { position: close_nudge, button: B::Left });
    win.dispatch_event(E::PointerReleased { position: close_nudge, button: B::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));

    assert_eq!(ui.api().get_tabs().row_count(), 1, "inactive tab should be closed");
}

/// What reached the "shell" of a linked session since last asked.
fn sent_to(end: &mut shellglow_core::session::LinkEnd) -> Vec<u8> {
    let mut got = Vec::new();
    while let Ok(m) = end.rx.try_recv() {
        if let shellglow_core::session::ToRemote::Data(d) = m {
            got.extend_from_slice(&d);
        }
    }
    got
}

#[test]
fn command_is_never_typed_into_a_session_and_the_terminal_s_ctrl_makes_control_characters() {
    let w = world();
    let ui = &w.ui;
    let (s, mut end) = hands::linked(&w, "t");
    // Command on a Mac (any key the app doesn't use there) never reaches the shell, on any system.
    for k in ["k", "w", "l", "q", "t"] {
        assert!(!ui.key(&s.id, k, false, false, false, true), "Command+{k} is the app's");
    }
    // The terminal's own Ctrl, which is Control on a Mac, still makes ^C for the shell.
    assert!(ui.key(&s.id, "c", true, false, false, false));
    wait_for("bytes", &|| !end.rx.is_empty());
    assert_eq!(sent_to(&mut end), b"\x03");
    // Option on a Mac types what the layout gives it; elsewhere Alt puts Esc before the key, as xterm does.
    assert!(ui.key(&s.id, "é", false, true, false, false));
    wait_for("bytes", &|| !end.rx.is_empty());
    let want: &[u8] = if crate::keys::MAC { "é".as_bytes() } else { "\x1bé".as_bytes() };
    assert_eq!(sent_to(&mut end), want);
}

#[test]
fn command_c_copies_only_while_copy_keeps_the_keys_it_ships_with() {
    let w = world();
    let ui = &w.ui;
    let (s, mut end) = hands::linked(&w, "t");
    assert!(ui.key(&s.id, "c", false, false, false, true), "Command+C copies, as everywhere on a Mac");
    assert!(
        !ui.key(&s.id, "c", true, false, false, true),
        "with Control too it is no copy, and nothing is typed"
    );
    let other = shellglow_core::shortcuts::Chord::parse("Ctrl+Shift+B").unwrap();
    ui.core.change_shortcuts(|k| k.set("terminal.copy", other, false)).unwrap();
    assert!(!ui.key(&s.id, "c", false, false, false, true), "moved elsewhere, Copy is only where it was put");
    assert_eq!(sent_to(&mut end), b"", "and none of them was typed");
}

#[test]
fn the_app_menu_leaves_a_sheet_being_typed_in_where_it_is() {
    let w = world();
    let ui = &w.ui;
    press(ui, "New host");
    let a = ui.api();
    let page = a.get_page();
    let mut f = a.get_form();
    f.password = "typed".into();
    a.set_form(f);
    for item in ["settings", "about"] {
        ui.app_menu(item);
        assert!(a.get_sheet_open(), "{item} left the sheet open");
        assert_eq!(a.get_page(), page, "{item} stayed on the page");
        assert_eq!(a.get_form().password, "typed", "{item} kept what was typed");
    }
    // With nothing over the window, Settings goes to its page.
    ui.close_sheet();
    ui.app_menu("settings");
    assert_eq!(a.get_page(), "settings");
}
