// SPDX-License-Identifier: GPL-3.0-only
//! The host and group editor.

use crate::ui::{Ui, strings};
use crate::{HostForm, HostHint, HostHints};
use shellglow_core::engine::host_keys;
use shellglow_core::model::{
    Group, Host, Id, Identity, Key, Macro, Options, Protocol, Proxy, Serial, Snippet,
};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::{Error, hosts};
use std::rc::Rc;

const TONES: [&str; 5] = ["", "amber", "teal", "red", "grey"];
const PARITY: [&str; 3] = ["none", "odd", "even"];
const FLOW: [&str; 3] = ["none", "software", "hardware"];
const DESK_CLIPBOARD: [&str; 4] = ["off", "to_remote", "from_remote", "both"];
const DESK_SCALING: [&str; 8] = ["fit", "original", "stretch", "50", "75", "125", "150", "200"];

fn reconnect_setting(protocol: Protocol) -> &'static str {
    if matches!(protocol, Protocol::Rdp | Protocol::Vnc) {
        "desktop.auto_reconnect"
    } else {
        "ssh.auto_reconnect"
    }
}

const DESK_CLIENTS: [&str; 2] = ["embedded", "system"];

/// A remote desktop host's two lists of its own, as the editor shows them after "As Settings say": its
/// colours, and its quality (RDP) or encoding (VNC). Each with the key it is kept under.
type DeskList = (&'static str, &'static [&'static str]);
fn desk_lists(p: Protocol) -> (DeskList, DeskList) {
    match p {
        Protocol::Rdp => (
            (host_keys::RDP_COLOR_DEPTH, &["32", "24", "16"]),
            (host_keys::RDP_QUALITY, &["best", "balanced", "low"]),
        ),
        _ => (
            (host_keys::VNC_COLOR_DEPTH, &["true", "high", "low"]),
            (host_keys::VNC_ENCODING, &["auto", "zrle", "trle", "hextile", "zlib", "raw"]),
        ),
    }
}

/// What went to the vault while a form was being saved, for when the rest of it fails.
#[derive(Default)]
struct Kept {
    password: Option<SecretRef>,
    proxy: Option<Proxy>,
}

fn pick<T: Clone>(v: &[Option<T>], i: i32) -> Option<T> {
    v.get(i.max(0) as usize).cloned().flatten()
}
fn find<T: PartialEq>(v: &[Option<T>], x: &Option<T>) -> i32 {
    v.iter().position(|y| y == x).unwrap_or(0) as i32
}
fn word(list: &[&str], i: i32) -> String {
    list.get(i.max(0) as usize).copied().unwrap_or("").to_string()
}
fn opt(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// A choice of three: 0 leaves it open, then yes and no.
fn three(v: Option<bool>) -> i32 {
    v.map_or(0, |v| if v { 1 } else { 2 })
}
fn of_three(i: i32) -> Option<bool> {
    (i > 0).then_some(i == 1)
}
fn number(v: Option<impl ToString>) -> slint::SharedString {
    v.map(|v| v.to_string()).unwrap_or_default().into()
}
/// Where a proxy is, as `HostForm.proxy_kept` writes it.
fn proxy_at(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

impl Ui {
    /// What each choice a host leaves open comes to in this folder, and who says so.
    fn form_hints(&self, group: Option<&str>) -> HostHints {
        let groups = self.core.groups();
        let set = &self.core.settings;
        let say = |id: &str| self.say(id, "", "");
        let from = |who: &str, what: &str| self.say("from-who", who, what);
        let given = |field: &dyn Fn(&Options) -> Option<String>| {
            hosts::given(group, &groups, field).map(|(who, what)| from(&who, &what))
        };
        // Its folder's, else the setting's, unless the organisation fixed that one.
        let hint = |key: &str, field: &dyn Fn(&Options) -> Option<String>, usual: String| -> HostHint {
            let fixed = set.get(key).locked;
            let who = say(if fixed { "managed" } else { "settings" });
            let text = given(field).filter(|_| !fixed).unwrap_or_else(|| from(&who, &usual));
            HostHint { text: text.into(), fixed }
        };
        let usual = |field: &dyn Fn(&Options) -> Option<String>, usual: &str| -> HostHint {
            let text = given(field).unwrap_or_else(|| from(&say("default"), usual));
            HostHint { text: text.into(), fixed: false }
        };
        let (on, off) = (say("on"), say("off"));
        let switch = |v: bool| if v { on.clone() } else { off.clone() };
        let (keep, server) = (say("title-keep"), say("title-server"));
        let folder = |f: &Option<String>| f.clone().filter(|f| !f.is_empty());
        let proxy = |o: &Options| {
            Some(match o.proxy.as_ref()? {
                Proxy::Socks5 { host, port, .. } => format!("SOCKS5 {}", proxy_at(host, *port)),
                Proxy::Http { host, port, .. } => format!("HTTP {}", proxy_at(host, *port)),
                Proxy::Command { command } => command.clone(),
            })
        };
        HostHints {
            font_size: hint(
                "terminal.font_size",
                &|o| o.font_size.map(|n| n.to_string()),
                set.int("terminal.font_size").to_string(),
            ),
            paste_delay: hint(
                "terminal.paste_delay_ms",
                &|o| o.paste_delay_ms.map(|n| n.to_string()),
                set.int("terminal.paste_delay_ms").to_string(),
            ),
            follow: hint(
                "sftp.follow_terminal",
                &|o| o.follow_folder.map(switch),
                switch(set.bool("sftp.follow_terminal")),
            ),
            post_quantum: hint(
                "ssh.post_quantum",
                &|o| o.post_quantum.map(switch),
                switch(set.bool("ssh.post_quantum")),
            ),
            backspace: usual(
                &|o| o.backspace_is_ctrl_h.map(|h| if h { "Ctrl+H" } else { "Ctrl+?" }.into()),
                "Ctrl+?",
            ),
            title: usual(&|o| o.lock_title.map(|l| if l { keep.clone() } else { server.clone() }), &server),
            remote_folder: given(&|o| folder(&o.remote_folder)).unwrap_or_else(|| say("home-folder")).into(),
            local_folder: given(&|o| folder(&o.local_folder)).unwrap_or_else(|| say("home-folder")).into(),
            proxy: given(&proxy).unwrap_or_else(|| say("none")).into(),
        }
    }
    /// The form's choices as this folder leaves them: what it hands down shows where the host says nothing.
    fn show_hints(&self, group: Option<&str>) {
        let a = self.api();
        a.set_form_hints(self.form_hints(group));
        let groups = self.core.groups();
        // What a folder runs when connected is the first line of the pickers of snippets and macros.
        let first = |named: Option<(String, String)>| {
            named.map_or_else(|| self.say("none", "", ""), |(who, what)| self.say("from-who", &who, &what))
        };
        let store = &self.core.store;
        let snippet = hosts::given(group, &groups, |o| o.startup_snippet.clone())
            .and_then(|(who, id)| Some((who, store.get::<Snippet>(&id).ok()??.label)));
        let recorded = hosts::given(group, &groups, |o| o.startup_macro.clone())
            .and_then(|(who, id)| Some((who, store.get::<Macro>(&id).ok()??.label)));
        slint::Model::set_row_data(&a.get_snippet_names(), 0, first(snippet).into());
        slint::Model::set_row_data(&a.get_macro_names(), 0, first(recorded).into());
    }
    /// Says what keeps the form from being saved: `at` names the field below the address it is about.
    fn form_problem(&self, at: &str, text: String) {
        let a = self.api();
        a.set_form_problem(text.into());
        a.set_form_problem_at(at.into());
        a.set_form_problem_turn(a.get_form_problem_turn().wrapping_add(1));
    }

    /// Fill the pickers the editor uses.
    pub fn prepare_form(&self, own: &str) {
        let none = self.say("none", "", "");
        let a = self.api();
        let groups = self.core.groups();
        let mut gi: Vec<Option<Id>> = vec![None];
        let mut gn = vec![none.clone()];
        let mut sorted: Vec<&Group> = groups.iter().collect();
        sorted.sort_by_key(|g| hosts::path(Some(&g.id), &groups).to_lowercase());
        // Nothing of the person's goes inside the organisation's groups.
        for g in sorted.into_iter().filter(|g| g.id != own && !shellglow_core::managed::is_managed(&g.id)) {
            gi.push(Some(g.id.clone()));
            gn.push(hosts::path(Some(&g.id), &groups));
        }
        a.set_group_names(strings(gn));
        let mut ii: Vec<Option<Id>> = vec![None];
        let mut names = vec![none.clone()];
        for i in self.core.store.all::<Identity>().unwrap_or_default() {
            ii.push(Some(i.id));
            names.push(i.label);
        }
        a.set_identity_names(strings(names));
        let mut ki: Vec<Option<Id>> = vec![None];
        let mut kn = vec![none.clone()];
        for k in self.core.store.all::<Key>().unwrap_or_default() {
            ki.push(Some(k.id));
            kn.push(match k.path {
                Some(path) => format!("{} · {path}", k.label),
                None => k.label,
            });
        }
        a.set_key_names(strings(kn));
        let mut ji: Vec<Option<Id>> = vec![None];
        let mut jn = vec![none.clone()];
        for h in self.core.hosts().into_iter().filter(|h| h.protocol == Protocol::Ssh && h.id != own) {
            ji.push(Some(h.id));
            jn.push(h.label);
        }
        a.set_jump_names(strings(jn));
        let mut si: Vec<Option<Id>> = vec![None];
        let mut sn = vec![none.clone()];
        // What a snippet asks for: it can't run by itself then, and the editor says so under the choice.
        let mut asks = vec![String::new()];
        for s in self.core.store.all::<Snippet>().unwrap_or_default() {
            si.push(Some(s.id));
            sn.push(s.label);
            asks.push(shellglow_core::snippets::unanswered(&s.script).join(", "));
        }
        a.set_snippet_names(strings(sn));
        a.set_snippet_asks(strings(asks));
        let mut mi: Vec<Option<Id>> = vec![None];
        let mut mn = vec![none];
        for m in self.core.store.all::<Macro>().unwrap_or_default() {
            mi.push(Some(m.id));
            mn.push(m.label);
        }
        a.set_macro_names(strings(mn));
        let mut themes = vec![self.say("default", "", "")];
        themes.extend(shellglow_core::terminal::theme::built_in().into_iter().map(|t| t.name));
        a.set_theme_names(strings(themes));
        a.set_protocols(strings(Protocol::ALL.iter().map(|p| crate::ui::protocol_name(self, *p))));
        a.set_default_ports(strings(Protocol::ALL.iter().map(|p| match p.default_port() {
            0 => String::new(),
            n => n.to_string(),
        })));
        let mut port_names = vec![String::new()];
        let mut ports = vec![self.say("port-later", "", "")];
        for p in shellglow_core::session::serial::ports() {
            ports.push(p.label());
            port_names.push(p.name);
        }
        a.set_serial_ports(strings(ports));
        let mut wsl = vec![self.say("default", "", "")];
        let mut wsl_ids = vec![String::new()];
        for h in self.core.wsl_hosts() {
            wsl.push(h.label);
            wsl_ids.push(h.address);
        }
        a.set_wsl_names(strings(wsl));
        a.set_form_problem("".into());
        a.set_form_problem_at("".into());
        let mut st = self.state.borrow_mut();
        st.form_groups = gi;
        st.form_identities = ii;
        st.form_keys = ki;
        st.form_jumps = ji;
        st.form_snippets = si;
        st.form_macros = mi;
        st.form_ports = port_names;
        st.form_wsl = wsl_ids;
    }

    pub fn new_host(&self, protocol: i32) {
        let group = self.state.borrow().group.clone();
        let p = Protocol::ALL.get(protocol.max(0) as usize).copied().unwrap_or_default();
        // What was typed in the search box is probably the address.
        let typed: String = self.api().get_host_search().into();
        let address =
            if self.api().get_page() == "hosts" && !typed.contains(' ') { typed } else { String::new() };
        self.show_form(Host { protocol: p, group, address, ..Host::default() }, false);
    }
    pub fn edit_host(&self, id: &str) {
        if shellglow_core::managed::is_managed(id) {
            return self.toast(&self.say("managed-locked", "", ""), 0);
        }
        if let Some(h) = self.core.host(id) {
            self.show_form(h, false);
        }
    }
    pub fn new_group(&self) {
        let parent = self.state.borrow().group.clone();
        self.show_form(Host { group: parent, ..Host::default() }, true);
    }
    pub fn edit_group(&self, id: &str) {
        if shellglow_core::managed::is_managed(id) {
            return self.toast(&self.say("managed-locked", "", ""), 0);
        }
        if let Ok(Some(g)) = self.core.store.get::<Group>(id) {
            let h = Host { id: g.id, label: g.name, group: g.parent, options: g.options, ..Host::default() };
            self.show_form(h, true);
        }
    }

    fn show_form(&self, h: Host, is_group: bool) {
        // The sheet is in the main window, whichever window asked for it.
        if self.win.get() != 0 {
            return self.in_main(|| self.show_form(h, is_group));
        }
        self.prepare_form(&h.id);
        self.show_hints(h.group.as_deref());
        let route = h
            .options
            .jump
            .as_ref()
            .filter(|j| j.len() > 1)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| self.core.host(id).map(|hop| hop.label))
                    .collect::<Vec<_>>()
                    .join(" → ")
            })
            .unwrap_or_default();
        self.api().set_jump_route(route.into());
        let set = &self.core.settings;
        let o = &h.options;
        let (ids, names) = self.highlight_choices(o.highlight.as_deref());
        self.api().set_highlight_names(strings(names));
        self.api().set_highlight_decided(self.highlight_decided());
        self.state.borrow_mut().form_highlights = ids;
        let flag = |v: Option<bool>, key: &str| v.unwrap_or_else(|| set.bool(key));
        let (proxy_kind, proxy_host, proxy_port) = match &o.proxy {
            None => (0, String::new(), String::new()),
            Some(Proxy::Socks5 { host, port, .. }) => (1, host.clone(), port.to_string()),
            Some(Proxy::Http { host, port, .. }) => (2, host.clone(), port.to_string()),
            Some(Proxy::Command { command }) => (3, command.clone(), String::new()),
        };
        let (proxy_user, proxy_kept) = match &o.proxy {
            Some(
                Proxy::Socks5 { host, port, user, password } | Proxy::Http { host, port, user, password },
            ) => (user.clone().unwrap_or_default(), password.as_ref().map(|_| proxy_at(host, *port))),
            _ => Default::default(),
        };
        let theme = match &o.theme {
            None => 0,
            Some(t) => {
                let all = shellglow_core::terminal::theme::built_in();
                all.iter().position(|x| x.name == *t).map_or(0, |i| i as i32 + 1)
            }
        };
        let se = h.serial.clone().unwrap_or_default();
        let baud = if se.baud == 0 { 9600 } else { se.baud };
        let mut speeds: Vec<u32> = shellglow_core::session::serial::SPEEDS.to_vec();
        if !speeds.contains(&baud) {
            speeds.push(baud);
            speeds.sort_unstable();
        }
        let a = self.api();
        a.set_speeds(strings(speeds.iter().map(ToString::to_string)));
        // Only the sources the organisation allows are offered (ADR 0006 P7).
        a.set_form_can_keep(self.core.vault_open());
        a.set_form_can_refer(self.core.can_refer_secrets());
        let (port, distro) = {
            let mut st = self.state.borrow_mut();
            if !st.form_ports.contains(&se.port) {
                st.form_ports.push(se.port.clone());
                let shown: Vec<slint::SharedString> =
                    slint::Model::iter(&a.get_serial_ports()).chain([se.port.as_str().into()]).collect();
                a.set_serial_ports(strings(shown));
            }
            let is_wsl = h.protocol == Protocol::Wsl;
            if is_wsl && !st.form_wsl.contains(&h.address) {
                st.form_wsl.push(h.address.clone());
                let shown: Vec<slint::SharedString> =
                    slint::Model::iter(&a.get_wsl_names()).chain([h.address.as_str().into()]).collect();
                a.set_wsl_names(strings(shown));
            }
            let find = |v: &[String], x: &str| v.iter().position(|y| y == x).unwrap_or(0) as i32;
            let d = if is_wsl { find(&st.form_wsl, &h.address) } else { 0 };
            let p = find(&st.form_ports, &se.port);
            st.form_speeds.clone_from(&speeds);
            (p, d)
        };
        let speed = speeds.iter().position(|s| *s == baud).unwrap_or(0) as i32;
        let ext = |k: &str| h.extra.get(k).cloned().unwrap_or_default();
        let (ea, eb) = match h.protocol {
            Protocol::Ftp => (ext("security"), String::new()),
            Protocol::S3 => (ext("region"), ext("bucket")),
            Protocol::AzureBlob => (ext("signin"), ext("container")),
            Protocol::Gcs => (ext("signin"), ext("bucket")),
            Protocol::Rdp => (ext(host_keys::DOMAIN), String::new()),
            _ => Default::default(),
        };
        // A remote desktop's own choices: the first of each list leaves it to Settings.
        let own = |key: &str, values: &[&str]| {
            values.iter().position(|v| *v == ext(key)).map_or(0, |i| i as i32 + 1)
        };
        let (colors, quality) = desk_lists(h.protocol);
        let desk_colors = own(colors.0, colors.1);
        let desk_quality = own(quality.0, quality.1);
        let desk_client = own(host_keys::CLIENT, &DESK_CLIENTS);
        let reference = match &o.password {
            Some(SecretRef::Vault(_) | SecretRef::Ask) | None => String::new(),
            Some(r) => r.to_string(),
        };
        let pos = |list: &[&str], v: &str| list.iter().position(|x| *x == v).unwrap_or(0) as i32;
        let env: Vec<String> = o.env.iter().flatten().map(|(k, v)| format!("{k}={v}")).collect();
        let f = {
            let st = self.state.borrow();
            HostForm {
                id: h.id.as_str().into(),
                label: h.label.as_str().into(),
                address: h.address.as_str().into(),
                port: o.port.map(|p| p.to_string()).unwrap_or_default().into(),
                username: o.username.clone().unwrap_or_default().into(),
                protocol: Protocol::ALL.iter().position(|p| *p == h.protocol).unwrap_or(0) as i32,
                group: find(&st.form_groups, &h.group),
                identity: find(&st.form_identities, &o.identity),
                key: find(&st.form_keys, &o.key),
                jump: find(&st.form_jumps, &o.jump.as_ref().and_then(|j| j.first().cloned())),
                tags: h.tags.join(", ").into(),
                notes: h.notes.as_str().into(),
                tone: pos(&TONES, &h.color),
                has_password: matches!(o.password, Some(SecretRef::Vault(_))),
                password: "".into(),
                secret_ref: reference.into(),
                proxy_kind,
                proxy_host: proxy_host.into(),
                proxy_port: proxy_port.into(),
                proxy_user: proxy_user.into(),
                proxy_password: "".into(),
                proxy_kept: proxy_kept.unwrap_or_default().into(),
                recorded: find(&st.form_macros, &o.startup_macro),
                font_size: number(o.font_size),
                backspace: three(o.backspace_is_ctrl_h),
                paste_delay: number(o.paste_delay_ms),
                title: three(o.lock_title),
                follow: three(o.follow_folder),
                post_quantum: three(o.post_quantum),
                remote_folder: o.remote_folder.clone().unwrap_or_default().into(),
                local_folder: o.local_folder.clone().unwrap_or_default().into(),
                env: env.join("\n").into(),
                command: o.command.clone().unwrap_or_default().into(),
                snippet: find(&st.form_snippets, &o.startup_snippet),
                theme,
                highlight: find(&st.form_highlights, &o.highlight),
                agent: flag(o.agent_auth, "ssh.agent")
                    || (o.agent_auth.is_none() && set.text("ssh.agent") != "off"),
                agent_forward: flag(o.agent_forwarding, "ssh.agent_forwarding"),
                // Both as the connection decides them, folders included: the choice of untrusted forwarding shows
                // whenever X11 is forwarded, also when a folder is what turns it on.
                x11: self.core.x11_forwarding(&h),
                x11_untrusted: self.core.x11_untrusted(&h),
                compression: flag(o.compression, "ssh.compression"),
                legacy: flag(o.legacy_algorithms, "ssh.allow_legacy_algorithms"),
                monitor: flag(o.monitoring, "ssh.monitoring"),
                log: flag(o.log_output, "terminal.log_output"),
                reconnect: flag(o.reconnect, reconnect_setting(h.protocol)),
                read_only: o.read_only.unwrap_or(false),
                serial_port: port,
                baud: speed,
                distro,
                data_bits: 8 - i32::from(if se.data_bits == 0 { 8 } else { se.data_bits }),
                parity: pos(&PARITY, &se.parity),
                stop_bits: i32::from(se.stop_bits.max(1)) - 1,
                flow: pos(&FLOW, &se.flow),
                charset: o.charset.clone().unwrap_or_default().into(),
                term: o.term.clone().unwrap_or_default().into(),
                keepalive: o.keepalive_secs.map(|k| k.to_string()).unwrap_or_default().into(),
                extra_a: ea.into(),
                extra_b: eb.into(),
                is_group,
                desk_client,
                desk_scaling: own(host_keys::SCALING, &DESK_SCALING),
                desk_clipboard: own(host_keys::CLIPBOARD, &DESK_CLIPBOARD),
                desk_size: ext(host_keys::RESOLUTION).into(),
                desk_colors,
                desk_quality,
                desk_monitors: ext(host_keys::ALL_MONITORS) == "true",
            }
        };
        let was_saved =
            is_group && !h.id.is_empty() || matches!(self.core.store.get::<Host>(&h.id), Ok(Some(_)));
        let turn = {
            let mut st = self.state.borrow_mut();
            st.form_was_saved = was_saved;
            st.form_shown_group.clone_from(&h.group);
            st.form_x11_chosen = (false, false);
            st.original_host = f.clone();
            st.form_host = h;
            st.form_turn = st.form_turn.wrapping_add(1);
            st.form_turn
        };
        a.set_form(f);
        self.forget_form_logins();
        a.set_sheet_open(true);
        // The sheet takes the keyboard each time a form is put in it.
        a.set_sheet_turn(turn);
    }

    /// Choose the folder local shells start in with the system's own window.
    pub fn form_folder_pick(self: &Rc<Self>) {
        self.spawn(crate::outside::pick_folder(), |ui, p| {
            if let Some(p) = p {
                ui.form_folder_put(&p.to_string_lossy());
            }
        });
    }
    pub(crate) fn form_folder_put(&self, folder: &str) {
        let a = self.api();
        let mut f = a.get_form();
        f.local_folder = folder.into();
        a.set_form(f);
    }

    /// Another folder was picked in the form: the X11 choices show what it gives. One the person changed stays,
    /// also once a folder picked in between happened to give the same.
    pub fn form_group_picked(&self, group: i32) {
        let a = self.api();
        let mut f = a.get_form();
        let (was, now) = {
            let mut st = self.state.borrow_mut();
            let was = Host { group: st.form_shown_group.clone(), ..st.form_host.clone() };
            st.form_shown_group = pick(&st.form_groups, group);
            let now = Host { group: st.form_shown_group.clone(), ..was.clone() };
            (was, now)
        };
        let chosen = {
            let mut st = self.state.borrow_mut();
            st.form_x11_chosen.0 |= f.x11 != self.core.x11_forwarding(&was);
            st.form_x11_chosen.1 |= f.x11_untrusted != self.core.x11_untrusted(&was);
            st.form_x11_chosen
        };
        if !chosen.0 {
            f.x11 = self.core.x11_forwarding(&now);
        }
        if !chosen.1 {
            f.x11_untrusted = self.core.x11_untrusted(&now);
        }
        f.group = group;
        a.set_form(f);
        let shown = self.state.borrow().form_shown_group.clone();
        self.show_hints(shown.as_deref());
    }

    fn still_saved(&self, id: &str, is_group: bool) -> Result<(), Error> {
        let store = &self.core.store;
        let there =
            if is_group { store.get::<Group>(id)?.is_some() } else { store.get::<Host>(id)?.is_some() };
        if there { Ok(()) } else { Err(Error::NotFound(id.into())) }
    }
    /// What is wrong with the fields below the address, and which. What came with the host and wasn't touched
    /// never keeps another change from being saved.
    fn check_form(&self, f: &HostForm) -> Result<(), (&'static str, String)> {
        let was = self.state.borrow().original_host.clone();
        let needed = || self.say("needed", "", "");
        for (at, text, old, least, most) in [
            ("font-size", &f.font_size, &was.font_size, 6, 72),
            ("paste-delay", &f.paste_delay, &was.paste_delay, 0, 5000),
        ] {
            let text = text.trim();
            let fits = text.is_empty() || text.parse::<i64>().is_ok_and(|n| (least..=most).contains(&n));
            if text != old.trim() && !fits {
                return Err((at, self.say("number-range", &least.to_string(), &most.to_string())));
            }
        }
        let folder = f.remote_folder.trim();
        if f.remote_folder != was.remote_folder && !folder.is_empty() && !folder.starts_with('/') {
            return Err(("remote-folder", self.say("whole-path", "", "")));
        }
        if f.proxy_kind > 0 && f.proxy_host.trim().is_empty() {
            return Err(("proxy", needed()));
        }
        if matches!(f.proxy_kind, 1 | 2) {
            let port = f.proxy_port.trim();
            if !port.is_empty() && !port.parse::<u16>().is_ok_and(|p| p > 0) {
                return Err(("proxy-port", self.say("out_of_range", "", "")));
            }
            if !f.proxy_password.is_empty() && f.proxy_user.trim().is_empty() {
                return Err(("proxy-user", needed()));
            }
        }
        Ok(())
    }
    pub fn save_form(self: &Rc<Self>) {
        let a = self.api();
        let f = a.get_form();
        let (mut h, shown) = {
            let st = self.state.borrow();
            // As the form shows it, with the folder its choices are shown for.
            (st.form_host.clone(), Host { group: st.form_shown_group.clone(), ..st.form_host.clone() })
        };
        let set = &self.core.settings;
        h.label = f.label.trim().into();
        let port = f.port.trim();
        let number = if port.is_empty() { Ok(None) } else { port.parse::<u16>().map(Some) };
        let Ok(port) = number else {
            return self.form_problem("", self.say("out_of_range", "", ""));
        };
        if let Err((at, why)) = self.check_form(&f) {
            return self.form_problem(at, why);
        }
        {
            let st = self.state.borrow();
            h.group = pick(&st.form_groups, f.group);
            let o = &mut h.options;
            o.identity = pick(&st.form_identities, f.identity);
            let selected = pick(&st.form_keys, f.key);
            if selected != o.key {
                shellglow_core::import::forget_other_keys(&mut h.extra);
            }
            o.key = selected;
            let first = pick(&st.form_jumps, f.jump);
            // The form shows the first of several; the rest stays while that one does.
            if o.jump.as_ref().and_then(|j| j.first()) != first.as_ref() {
                o.jump = first.map(|j| vec![j]);
            }
            o.startup_snippet = pick(&st.form_snippets, f.snippet);
            o.startup_macro = pick(&st.form_macros, f.recorded);
        }
        h.protocol = Protocol::ALL.get(f.protocol.max(0) as usize).copied().unwrap_or_default();
        h.address = f.address.trim().into();
        h.tags = f.tags.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        h.notes = f.notes.as_str().into();
        h.color = word(&TONES, f.tone);
        let o: &mut Options = &mut h.options;
        o.port = port;
        o.username = opt(&f.username);
        // Only what differs from the default is kept, so a group or a setting can still decide.
        let keep = |v: bool, old: Option<bool>, key: &str| {
            if old.is_some() || v != set.bool(key) { Some(v) } else { None }
        };
        let agent_on = set.text("ssh.agent") != "off";
        o.agent_auth = if o.agent_auth.is_some() || f.agent != agent_on { Some(f.agent) } else { None };
        o.agent_forwarding = keep(f.agent_forward, o.agent_forwarding, "ssh.agent_forwarding");
        o.x11_forwarding = self.core.x11_forwarding_to_save(&shown, f.x11);
        o.x11_untrusted = self.core.x11_untrusted_to_save(&shown, f.x11_untrusted);
        o.compression = keep(f.compression, o.compression, "ssh.compression");
        o.legacy_algorithms = keep(f.legacy, o.legacy_algorithms, "ssh.allow_legacy_algorithms");
        o.monitoring = keep(f.monitor, o.monitoring, "ssh.monitoring");
        o.log_output = keep(f.log, o.log_output, "terminal.log_output");
        o.reconnect = keep(f.reconnect, o.reconnect, reconnect_setting(h.protocol));
        o.read_only = (f.read_only || o.read_only.is_some()).then_some(f.read_only);
        o.command = opt(&f.command);
        o.term = opt(&f.term);
        o.keepalive_secs = f.keepalive.trim().parse().ok();
        o.font_size = f.font_size.trim().parse().ok();
        o.paste_delay_ms = f.paste_delay.trim().parse().ok();
        o.backspace_is_ctrl_h = of_three(f.backspace);
        o.lock_title = of_three(f.title);
        o.follow_folder = of_three(f.follow);
        o.post_quantum = of_three(f.post_quantum);
        o.remote_folder = opt(&f.remote_folder);
        o.local_folder = opt(&f.local_folder);
        o.charset = opt(&f.charset);
        o.highlight = pick(&self.state.borrow().form_highlights, f.highlight);
        o.theme = (f.theme > 0)
            .then(|| {
                shellglow_core::terminal::theme::built_in().get(f.theme as usize - 1).map(|t| t.name.clone())
            })
            .flatten();
        let env: std::collections::BTreeMap<String, String> = f
            .env
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .filter(|(k, _)| !k.is_empty())
            .collect();
        o.env = (!env.is_empty()).then_some(env);
        let ph = f.proxy_host.trim().to_string();
        let pp = f.proxy_port.trim().parse().unwrap_or(if f.proxy_kind == 2 { 3128 } else { 1080 });
        let user = opt(&f.proxy_user);
        // The password kept goes to the proxy it was given for only: another address asks for it again.
        let password =
            match &o.proxy {
                Some(
                    Proxy::Socks5 { host, port, password, .. } | Proxy::Http { host, port, password, .. },
                ) if *host == ph && *port == pp && user.is_some() => password.clone(),
                _ => None,
            };
        o.proxy = match f.proxy_kind {
            1 => Some(Proxy::Socks5 { host: ph, port: pp, user, password }),
            2 => Some(Proxy::Http { host: ph, port: pp, user, password }),
            3 => Some(Proxy::Command { command: ph }),
            _ => None,
        };
        let reference = f.secret_ref.trim();
        if !reference.is_empty() {
            match reference.parse::<SecretRef>() {
                Ok(r) => o.password = Some(r),
                Err(e) => return self.form_problem("reference", e),
            }
        }
        h.serial = (h.protocol == Protocol::Serial).then(|| Serial {
            port: self
                .state
                .borrow()
                .form_ports
                .get(f.serial_port.max(0) as usize)
                .cloned()
                .unwrap_or_default(),
            baud: self.state.borrow().form_speeds.get(f.baud.max(0) as usize).copied().unwrap_or(9600),
            data_bits: (8 - f.data_bits.clamp(0, 3)) as u8,
            parity: word(&PARITY, f.parity),
            stop_bits: (f.stop_bits + 1) as u8,
            flow: word(&FLOW, f.flow),
        });
        match h.protocol {
            Protocol::Wsl => {
                let d = self.state.borrow().form_wsl.get(f.distro.max(0) as usize).cloned();
                h.address = d.unwrap_or_default();
            }
            Protocol::Ftp => {
                h.extra.insert("security".into(), f.extra_a.as_str().into());
            }
            Protocol::S3 => {
                h.extra.insert("region".into(), f.extra_a.as_str().into());
                h.extra.insert("bucket".into(), f.extra_b.as_str().into());
            }
            Protocol::AzureBlob => {
                h.extra.insert("signin".into(), f.extra_a.as_str().into());
                h.extra.insert("container".into(), f.extra_b.as_str().into());
            }
            Protocol::Gcs => {
                h.extra.insert("signin".into(), f.extra_a.as_str().into());
                h.extra.insert("bucket".into(), f.extra_b.as_str().into());
            }
            Protocol::Rdp | Protocol::Vnc => {
                // Each is kept only when the host chooses for itself: left out, Settings decide.
                let mut keep = |key: &str, value: &str| match value.trim() {
                    "" => drop(h.extra.remove(key)),
                    v => drop(h.extra.insert(key.into(), v.into())),
                };
                let chosen = |values: &[&'static str], i: i32| {
                    usize::try_from(i - 1).ok().and_then(|i| values.get(i).copied())
                };
                let size = f.desk_size.to_lowercase().replace(' ', "").replace('×', "x");
                if !size.is_empty() && shellglow_core::desktop::parse_resolution(&size).is_none() {
                    return self.form_problem("", self.say("desk-size-wrong", "", ""));
                }
                let (colors, quality) = desk_lists(h.protocol);
                keep(host_keys::CLIENT, chosen(&DESK_CLIENTS, f.desk_client).unwrap_or(""));
                keep(host_keys::RESOLUTION, &size);
                keep(host_keys::SCALING, chosen(&DESK_SCALING, f.desk_scaling).unwrap_or(""));
                keep(host_keys::CLIPBOARD, chosen(&DESK_CLIPBOARD, f.desk_clipboard).unwrap_or(""));
                keep(colors.0, chosen(colors.1, f.desk_colors).unwrap_or(""));
                keep(quality.0, chosen(quality.1, f.desk_quality).unwrap_or(""));
                if h.protocol == Protocol::Rdp {
                    keep(host_keys::DOMAIN, f.extra_a.as_str());
                    keep(host_keys::ALL_MONITORS, if f.desk_monitors { "true" } else { "" });
                }
            }
            _ => {}
        }
        if !f.is_group
            && let Some((_, why)) = hosts::validate(&h).first()
        {
            return self.form_problem("", self.say(why, "", ""));
        }
        // Said before the password leaves the form and goes to the vault for something that is gone.
        let was_saved = self.state.borrow().form_was_saved;
        if was_saved && let Err(e) = self.still_saved(&h.id, f.is_group) {
            return self.form_problem("", self.not_saved(&e));
        }
        // Before the password leaves the form, so it is still there once the vault is made.
        if (!f.password.is_empty() || !f.proxy_password.is_empty()) && self.core.vault_to_make() {
            return self.toast_error(&Error::Denied(shellglow_core::engine::NO_VAULT.into()));
        }
        // Pressed twice: once is enough.
        if std::mem::replace(&mut self.state.borrow_mut().saving, true) {
            return;
        }
        // The password goes to the vault first; the host only keeps where it is.
        let password = Secret::new(f.password.as_str());
        let for_proxy = Secret::new(f.proxy_password.as_str());
        let mut cleared = f.clone();
        cleared.password = "".into();
        cleared.proxy_password = "".into();
        a.set_form(cleared);
        let core = self.core.clone();
        let is_group = f.is_group;
        let name = if h.label.is_empty() { h.address.clone() } else { h.label.clone() };
        let turn = self.state.borrow().form_turn;
        self.spawn(
            async move {
                if !password.is_empty() {
                    let kept = core.keep_secret(&h.label, password).await.map_err(|e| (e, None))?;
                    h.options.password = Some(kept);
                }
                let mut kept = Kept { password: h.options.password.clone(), proxy: None };
                if let Some(Proxy::Socks5 { password, .. } | Proxy::Http { password, .. }) =
                    h.options.proxy.as_mut().filter(|_| !for_proxy.is_empty())
                {
                    match core.keep_secret(&format!("{}-proxy", h.label), for_proxy).await {
                        Ok(r) => *password = Some(r),
                        Err(e) => return Err((e, Some(kept))),
                    }
                    kept.proxy.clone_from(&h.options.proxy);
                }
                let saved = if is_group {
                    let g = Group { id: h.id, name: h.label, parent: h.group, options: h.options };
                    if was_saved { core.edit_group_undoable(g) } else { core.save_group_undoable(g) }
                } else if was_saved {
                    core.edit_host_undoable(h)
                } else {
                    core.save_host_undoable(h)
                };
                saved.map(|(_, change)| change).map_err(|e| (e, Some(kept)))
            },
            move |ui: &Rc<Ui>, done: Result<Option<u64>, (Error, Option<Kept>)>| {
                ui.state.borrow_mut().saving = false;
                let change = match done {
                    Ok(change) => change,
                    Err((e, kept)) => {
                        // The password is already in the vault: the form keeps where, so pressing Save again
                        // doesn't lose it.
                        let a = slint::ComponentHandle::global::<crate::Api>(&ui.app);
                        let mut f = a.get_form();
                        let same = ui.state.borrow().form_turn == turn;
                        let kept = kept.filter(|_| same).unwrap_or_default();
                        if let Some(r @ SecretRef::Vault(_)) = kept.password {
                            ui.state.borrow_mut().form_host.options.password = Some(r);
                            f.has_password = true;
                        }
                        if let Some(Proxy::Socks5 { host, port, .. } | Proxy::Http { host, port, .. }) =
                            &kept.proxy
                        {
                            f.proxy_kept = proxy_at(host, *port).into();
                            f.proxy_port = port.to_string().into();
                            ui.state.borrow_mut().form_host.options.proxy = kept.proxy;
                        }
                        if same {
                            a.set_form(f);
                        }
                        return ui.toast_error(&e);
                    }
                };
                ui.form_saved(turn);
                ui.toast_undo(&ui.say("saved", &name, ""), change);
                ui.refresh_hosts();
            },
        );
    }
}
