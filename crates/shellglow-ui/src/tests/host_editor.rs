// SPDX-License-Identifier: GPL-3.0-only
//! The host editor's fields below the address: each option a host can hold is shown, kept and given back.

use super::*;
use shellglow_core::model::{Group, Host, Macro, Options, Protocol, Proxy};
use shellglow_core::secret::{Secret, SecretRef};
use std::time::Duration;

/// Save the editor and wait for the host to be as expected. No event loop runs here, so what follows a save in
/// the window (the editor closing) is done by hand.
fn save(w: &World, id: &str, done: impl Fn(&Options) -> bool) -> Options {
    w.ui.save_form();
    for _ in 0..500 {
        let o = w.ui.core.host(id).unwrap().options;
        if done(&o) {
            w.ui.state.borrow_mut().saving = false;
            return o;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the host wasn't saved: {}", w.ui.api().get_form_problem());
}
fn change(w: &World, f: impl FnOnce(&mut crate::HostForm)) {
    let a = w.ui.api();
    let mut form = a.get_form();
    f(&mut form);
    a.set_form(form);
}
fn host(w: &World, id: &str, group: Option<&str>, options: Options) {
    let h = Host {
        id: id.into(),
        label: id.into(),
        address: "box.example".into(),
        group: group.map(String::from),
        options,
        ..Host::default()
    };
    w.ui.core.store.put_all(&[h], "test").unwrap();
}

#[test]
fn every_option_of_a_host_is_in_its_editor_and_saving_it_unchanged_keeps_them_all() {
    let w = world();
    let recorded = Macro { id: "m1".into(), label: "greet".into(), ..Macro::default() };
    w.ui.core.store.put_all(&[recorded], "test").unwrap();
    let all = Options {
        startup_macro: Some("m1".into()),
        post_quantum: Some(false),
        follow_folder: Some(false),
        remote_folder: Some("/srv".into()),
        local_folder: Some("/home/ana".into()),
        font_size: Some(18),
        charset: Some("ISO-8859-1".into()),
        backspace_is_ctrl_h: Some(true),
        paste_delay_ms: Some(40),
        lock_title: Some(true),
        proxy: Some(Proxy::Http {
            host: "proxy.example".into(),
            port: 8080,
            user: Some("ana".into()),
            password: Some(SecretRef::OnePassword("op://Work/proxy/password".into())),
        }),
        ..Options::default()
    };
    host(&w, "h1", None, all.clone());
    w.ui.edit_host("h1");
    let f = w.ui.api().get_form();
    assert_eq!((f.recorded, f.post_quantum, f.follow, f.backspace, f.title), (1, 2, 2, 1, 1));
    assert_eq!((f.font_size.as_str(), f.paste_delay.as_str()), ("18", "40"));
    assert_eq!((f.remote_folder.as_str(), f.local_folder.as_str()), ("/srv", "/home/ana"));
    assert_eq!((f.proxy_user.as_str(), f.proxy_kept.as_str()), ("ana", "proxy.example:8080"));
    assert!(f.proxy_password.is_empty() && f.charset == "ISO-8859-1");
    change(&w, |f| f.notes = "seen".into());
    w.ui.save_form();
    for _ in 0..500 {
        if w.ui.core.host("h1").unwrap().notes == "seen" {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    w.ui.state.borrow_mut().saving = false;
    let h = w.ui.core.host("h1").unwrap();
    assert_eq!((h.notes.as_str(), h.options), ("seen", all));
    // Each is given back to its folder and Settings by hand.
    w.ui.edit_host("h1");
    change(&w, |f| {
        (f.recorded, f.post_quantum, f.follow, f.backspace, f.title, f.proxy_kind) = (0, 0, 0, 0, 0, 0);
        for text in [&mut f.font_size, &mut f.paste_delay, &mut f.remote_folder, &mut f.local_folder] {
            *text = "".into();
        }
        f.charset = "".into();
    });
    assert_eq!(save(&w, "h1", |o| o.proxy.is_none()), Options::default());
}

#[test]
fn what_a_host_leaves_open_says_what_its_folder_or_settings_make_of_it() {
    let w = world();
    let ui = &w.ui;
    let recorded = Macro { id: "m1".into(), label: "greet".into(), ..Macro::default() };
    ui.core.store.put_all(&[recorded], "test").unwrap();
    let options = Options {
        font_size: Some(20),
        backspace_is_ctrl_h: Some(true),
        startup_macro: Some("m1".into()),
        remote_folder: Some("/srv".into()),
        proxy: Some(Proxy::Socks5 { host: "p".into(), port: 1080, user: None, password: None }),
        ..Options::default()
    };
    let outer = Group { id: "g1".into(), name: "Production".into(), options, ..Group::default() };
    let inner = Group { id: "g2".into(), name: "Web".into(), parent: Some("g1".into()), ..Group::default() };
    ui.core.store.put_all(&[outer, inner], "test").unwrap();
    host(&w, "h1", Some("g2"), Options::default());
    ui.edit_host("h1");
    let a = ui.api();
    let hints = a.get_form_hints();
    assert_eq!(hints.font_size.text, "Production: 20");
    assert_eq!(hints.backspace.text, "Production: Ctrl+H");
    assert_eq!(hints.title.text, "Default: The server may change it");
    assert_eq!(hints.paste_delay.text, "Settings: 0");
    assert_eq!(hints.follow.text, "Settings: On");
    assert_eq!(hints.remote_folder, "Production: /srv");
    assert_eq!(hints.local_folder, "Your home folder");
    assert_eq!(hints.proxy, "Production: SOCKS5 p:1080");
    assert_eq!(a.get_macro_names().row_data(0).unwrap(), "Production: greet");
    assert_eq!(a.get_snippet_names().row_data(0).unwrap(), "None");
    // Out of the folder, what it handed down goes.
    a.invoke_form_group_picked(0);
    let hints = a.get_form_hints();
    assert_eq!(hints.font_size.text, "Settings: 13");
    assert_eq!(hints.proxy, "None");
    assert_eq!(a.get_macro_names().row_data(0).unwrap(), "None");
}

#[test]
fn what_the_organisation_decided_shows_in_place_of_the_host_s_own_and_is_what_applies() {
    struct Fixed;
    impl shellglow_policy::Source for Fixed {
        fn read(
            &self,
            layer: shellglow_policy::Layer,
        ) -> std::collections::BTreeMap<String, shellglow_policy::RawValue> {
            if layer != shellglow_policy::Layer::MachineManaged {
                return Default::default();
            }
            ["terminal.font_size", "terminal.paste_delay_ms", "ssh.post_quantum", "sftp.follow_terminal"]
                .into_iter()
                .zip([15, 70, 1, 0])
                .map(|(k, v)| (k.to_string(), shellglow_policy::RawValue::Dword(v)))
                .collect()
        }
    }
    let w = world_with(shellglow_policy::Policy::load(&Fixed));
    let own = Options {
        font_size: Some(30),
        paste_delay_ms: Some(5),
        post_quantum: Some(false),
        follow_folder: Some(true),
        ..Options::default()
    };
    host(&w, "h1", None, own.clone());
    w.ui.edit_host("h1");
    let hints = w.ui.api().get_form_hints();
    for (hint, value) in [
        (&hints.font_size, "15"),
        (&hints.paste_delay, "70"),
        (&hints.post_quantum, "On"),
        (&hints.follow, "Off"),
    ] {
        assert!(hint.fixed);
        assert_eq!(hint.text, format!("Managed by your organisation: {value}"));
    }
    let core = &w.ui.core;
    assert_eq!(core.decided_number(own.font_size.map(u32::from), "terminal.font_size"), 15);
    assert_eq!(core.decided_number(own.paste_delay_ms, "terminal.paste_delay_ms"), 70);
    assert!(!core.decided(own.follow_folder, "sftp.follow_terminal"));
    // What the host says stays with it, for when the organisation no longer decides.
    change(&w, |f| f.tags = "prod".into());
    w.ui.save_form();
    for _ in 0..500 {
        if !core.host("h1").unwrap().tags.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(core.host("h1").unwrap().options, own);
}

#[test]
fn a_proxy_s_password_goes_to_the_vault_and_only_to_the_proxy_it_is_for() {
    let w = world();
    let ui = &w.ui;
    ui.core.create_vault(&Secret::new(MASTER)).unwrap();
    host(&w, "h1", None, Options::default());
    ui.edit_host("h1");
    change(&w, |f| {
        (f.proxy_kind, f.proxy_host, f.proxy_port) = (1, "proxy.example".into(), "1080".into());
        f.proxy_password = "open sesame".into();
    });
    // A password without a name is said where it is, before anything is kept.
    ui.save_form();
    let a = ui.api();
    assert_eq!(
        (a.get_form_problem_at().as_str(), a.get_form_problem().as_str()),
        ("proxy-user", "This is needed")
    );
    change(&w, |f| f.proxy_user = "ana".into());
    let o = save(&w, "h1", |o| o.proxy.is_some());
    let Some(Proxy::Socks5 { user, password: Some(kept @ SecretRef::Vault(_)), .. }) = &o.proxy else {
        panic!("{:?}", o.proxy)
    };
    assert_eq!(user.as_deref(), Some("ana"));
    assert_eq!(ui.core.secrets.get(kept).unwrap(), Secret::new("open sesame"));
    assert!(!format!("{o:?}").contains("sesame"));
    assert!(a.get_form().proxy_password.is_empty(), "off the form");
    // Another name for the same proxy keeps it; another address doesn't get it.
    ui.edit_host("h1");
    assert_eq!(a.get_form().proxy_kept, "proxy.example:1080");
    change(&w, |f| f.proxy_user = "bea".into());
    let o = save(&w, "h1", |o| matches!(&o.proxy, Some(Proxy::Socks5 { user: Some(u), .. }) if u == "bea"));
    assert!(matches!(&o.proxy, Some(Proxy::Socks5 { password: Some(_), .. })));
    ui.edit_host("h1");
    change(&w, |f| f.proxy_host = "elsewhere.example".into());
    let o = save(
        &w,
        "h1",
        |o| matches!(&o.proxy, Some(Proxy::Socks5 { host, .. }) if host == "elsewhere.example"),
    );
    assert!(matches!(&o.proxy, Some(Proxy::Socks5 { password: None, .. })));
}

#[test]
fn a_wrong_value_is_said_at_its_field_and_one_that_came_with_the_host_stops_nothing() {
    let w = world();
    let ui = &w.ui;
    host(&w, "h1", None, Options { remote_folder: Some("logs".into()), ..Options::default() });
    ui.edit_host("h1");
    let a = ui.api();
    let problem = |f: &dyn Fn(&mut crate::HostForm)| {
        let was = a.get_form();
        change(&w, |form| f(form));
        ui.save_form();
        a.set_form(was);
        (a.get_form_problem_at().to_string(), a.get_form_problem().to_string())
    };
    let said = |at: &str, text: &str| (at.to_string(), text.to_string());
    assert_eq!(problem(&|f| f.font_size = "5".into()), said("font-size", "Use a number from 6 to 72"));
    assert_eq!(
        problem(&|f| f.paste_delay = "soon".into()),
        said("paste-delay", "Use a number from 0 to 5000")
    );
    assert_eq!(
        problem(&|f| f.remote_folder = "var".into()),
        said("remote-folder", "Write the whole path, starting with /")
    );
    assert_eq!(problem(&|f| f.proxy_kind = 2), said("proxy", "This is needed"));
    let port = problem(&|f| (f.proxy_kind, f.proxy_host, f.proxy_port) = (1, "p".into(), "0".into()));
    assert_eq!(port, said("proxy-port", "Use a number from 1 to 65535"));
    // Said beside Save too, and the host is as it was.
    assert!(!labelled(ui, "Use a number from 1 to 65535").is_empty());
    assert!(ui.core.host("h1").unwrap().options.proxy.is_none());
    change(&w, |f| f.font_size = "16".into());
    let o = save(&w, "h1", |o| o.font_size == Some(16));
    assert_eq!(o.remote_folder.as_deref(), Some("logs"));
}

#[test]
fn the_editor_shows_files_and_text_only_where_they_mean_something() {
    let w = world();
    // Tall enough for the whole editor: what is scrolled out of sight isn't found.
    w.ui.app.window().set_size(slint::LogicalSize::new(1200.0, 2400.0));
    let beside = labelled(&w.ui, "Files").len();
    let sections = |p: Protocol| {
        host(&w, "h1", None, Options::default());
        let mut h = w.ui.core.host("h1").unwrap();
        h.protocol = p;
        w.ui.core.store.put_all(&[h], "test").unwrap();
        w.ui.edit_host("h1");
        // The side of the window has a Files of its own.
        [labelled(&w.ui, "Files").len() > beside, !labelled(&w.ui, "Text, keys and paste").is_empty()]
    };
    assert_eq!(sections(Protocol::Ssh), [true, true]);
    assert_eq!(sections(Protocol::Sftp), [true, false]);
    assert_eq!(sections(Protocol::Telnet), [false, true]);
    assert_eq!(sections(Protocol::Vnc), [false, false]);
    // The same hosts as the Files page opens, whatever kinds there are.
    for p in Protocol::ALL {
        let opens = Ui::keeps_files(&Host { protocol: p, ..Host::default() });
        assert_eq!(sections(p)[0], opens, "{p:?}");
    }
}
