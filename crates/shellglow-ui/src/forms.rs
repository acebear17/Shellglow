// SPDX-License-Identifier: GPL-3.0-only
//! The host and group editor.

use crate::HostForm;
use crate::ui::{Ui, strings};
use shellglow_core::engine::host_keys;
use shellglow_core::model::{Group, Host, Id, Identity, Key, Options, Protocol, Proxy, Serial, Snippet};
use shellglow_core::secret::{Secret, SecretRef};
use shellglow_core::{Error, hosts};
use std::rc::Rc;

const TONES: [&str; 5] = ["", "amber", "teal", "red", "grey"];
const PARITY: [&str; 3] = ["none", "odd", "even"];
const FLOW: [&str; 3] = ["none", "software", "hardware"];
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

impl Ui {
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
        let mut sn = vec![none];
        for s in self.core.store.all::<Snippet>().unwrap_or_default() {
            si.push(Some(s.id));
            sn.push(s.label);
        }
        a.set_snippet_names(strings(sn));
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
        let mut st = self.state.borrow_mut();
        st.form_groups = gi;
        st.form_identities = ii;
        st.form_keys = ki;
        st.form_jumps = ji;
        st.form_snippets = si;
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
                reconnect: flag(o.reconnect, "ssh.auto_reconnect"),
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
    }

    fn still_saved(&self, id: &str, is_group: bool) -> Result<(), Error> {
        let store = &self.core.store;
        let there =
            if is_group { store.get::<Group>(id)?.is_some() } else { store.get::<Host>(id)?.is_some() };
        if there { Ok(()) } else { Err(Error::NotFound(id.into())) }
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
            return a.set_form_problem(self.say("out_of_range", "", "").into());
        };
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
        o.reconnect = keep(f.reconnect, o.reconnect, "ssh.auto_reconnect");
        o.read_only = (f.read_only || o.read_only.is_some()).then_some(f.read_only);
        o.command = opt(&f.command);
        o.term = opt(&f.term);
        o.keepalive_secs = f.keepalive.trim().parse().ok();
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
        // How to sign in to the proxy isn't in the form: it stays as long as the proxy does.
        let (user, password) = match &o.proxy {
            Some(Proxy::Socks5 { host, port, user, password })
            | Some(Proxy::Http { host, port, user, password })
                if *host == ph && *port == pp =>
            {
                (user.clone(), password.clone())
            }
            _ => (None, None),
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
                Err(e) => return a.set_form_problem(e.into()),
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
                    return a.set_form_problem(self.say("desk-size-wrong", "", "").into());
                }
                let (colors, quality) = desk_lists(h.protocol);
                keep(host_keys::CLIENT, chosen(&DESK_CLIENTS, f.desk_client).unwrap_or(""));
                keep(host_keys::RESOLUTION, &size);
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
            return a.set_form_problem(self.say(why, "", "").into());
        }
        // Said before the password leaves the form and goes to the vault for something that is gone.
        let was_saved = self.state.borrow().form_was_saved;
        if was_saved && let Err(e) = self.still_saved(&h.id, f.is_group) {
            return a.set_form_problem(self.not_saved(&e).into());
        }
        // Pressed twice: once is enough.
        if std::mem::replace(&mut self.state.borrow_mut().saving, true) {
            return;
        }
        // The password goes to the vault first; the host only keeps where it is.
        let password = Secret::new(f.password.as_str());
        let mut cleared = f.clone();
        cleared.password = "".into();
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
                let kept = h.options.password.clone();
                let saved = if is_group {
                    let g = Group { id: h.id, name: h.label, parent: h.group, options: h.options };
                    if was_saved { core.edit_group_undoable(g) } else { core.save_group_undoable(g) }
                } else if was_saved {
                    core.edit_host_undoable(h)
                } else {
                    core.save_host_undoable(h)
                };
                saved.map(|(_, change)| change).map_err(|e| (e, kept))
            },
            move |ui: &Rc<Ui>, done: Result<Option<u64>, (Error, Option<SecretRef>)>| {
                ui.state.borrow_mut().saving = false;
                let change = match done {
                    Ok(change) => change,
                    Err((e, kept)) => {
                        // The password is already in the vault: the form keeps where, so pressing Save again
                        // doesn't lose it.
                        let a = slint::ComponentHandle::global::<crate::Api>(&ui.app);
                        let mut f = a.get_form();
                        let same = ui.state.borrow().form_turn == turn;
                        if let Some(r @ SecretRef::Vault(_)) = kept.filter(|_| same) {
                            ui.state.borrow_mut().form_host.options.password = Some(r);
                            f.has_password = true;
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
