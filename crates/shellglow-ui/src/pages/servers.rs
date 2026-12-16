// SPDX-License-Identifier: GPL-3.0-only
//! The servers a person can start on this computer, and what the firewall does with them.

use crate::ui::{Ui, model};
use crate::{PlainRow, ServerRow};
use shellglow_core::secret::Secret;
use shellglow_core::servers::{Change, NotStarted, ServerEvent, ServerHandle, ServerKind, firewall, setup};
use slint::Model;

impl Ui {
    /// Every server, whether it is enabled, and where it runs.
    pub fn refresh_servers(&self) {
        // Places to compare come from the same list as the file page's.
        crate::ui::with_ui(|ui| ui.refresh_places());
        let set = &self.core.settings;
        let network = set.bool("servers.allow_non_loopback");
        let rows = setup::KINDS
            .iter()
            .map(|(k, key)| {
                let live = self.core.servers.get(*k);
                let locked = set.get(key).locked || set.get("servers.enabled").locked;
                let (reach, reach_warn) =
                    live.as_ref().map(|h| self.reach(*k, h, network)).unwrap_or_default();
                ServerRow {
                    reach: reach.into(),
                    reach_warn,
                    id: k.name().into(),
                    title: self.server_title(*k).into(),
                    note: self
                        .say(&format!("server-{}", k.name().to_lowercase().replace(' ', "-")), "", "")
                        .into(),
                    address: live.as_ref().map(|h| h.addr().to_string()).unwrap_or_default().into(),
                    running: live.is_some(),
                    enabled: set.bool("servers.enabled") && set.bool(key),
                    locked,
                    folder: !matches!(
                        k,
                        ServerKind::Dhcp | ServerKind::Iperf | ServerKind::Dns | ServerKind::Ntp
                    ),
                    password: matches!(
                        k,
                        ServerKind::Http | ServerKind::Ftp | ServerKind::Ssh | ServerKind::Telnet
                    ),
                    dhcp: *k == ServerKind::Dhcp,
                    writes: matches!(
                        k,
                        ServerKind::Http | ServerKind::Ftp | ServerKind::Tftp | ServerKind::Ssh
                    ),
                    list: matches!(k, ServerKind::Cron | ServerKind::Dns),
                    port: setup::usual_port(*k).to_string().into(),
                    fingerprint: live
                        .as_ref()
                        .and_then(|h| h.host_key_fingerprint())
                        .unwrap_or_default()
                        .into(),
                }
            })
            .collect();
        let a = self.api();
        a.set_servers(model(rows));
        self.refresh_peers();
        a.set_server_network(set.bool("servers.allow_non_loopback"));
        a.set_ntp_stratum(shellglow_core::servers::NTP_STRATUM.to_string().into());
        if !a.get_server_network() {
            a.set_server_firewall("".into());
        }
        if a.get_server_form().server.is_empty()
            && let Some(ip) = setup::own_address()
        {
            let [x, y, z, _] = ip.octets();
            let mut f = a.get_server_form();
            f.server = ip.to_string().into();
            f.first = format!("{x}.{y}.{z}.100").into();
            f.last = format!("{x}.{y}.{z}.200").into();
            f.mask = "255.255.255.0".into();
            f.minutes = "720".into();
            a.set_server_form(f);
        }
    }
    /// Who has used the server in view; for DHCP, the devices and their addresses.
    pub fn refresh_peers(&self) {
        let a = self.api();
        let at = usize::try_from(a.get_server_at()).ok();
        let Some((kind, _)) = at.and_then(|i| setup::KINDS.get(i)) else { return };
        let running = self.core.servers.get(*kind);
        let dhcp = *kind == ServerKind::Dhcp;
        let kept = if dhcp {
            match self.core.dhcp_reservations() {
                Ok(list) => {
                    a.set_reservations_failed(false);
                    list
                }
                Err(_) => {
                    a.set_reservations_failed(true);
                    a.set_reservations(model(Vec::new()));
                    a.set_peers(model(Vec::new()));
                    return;
                }
            }
        } else {
            Vec::new()
        };
        let rows = if dhcp {
            let leases = running.map(|h| h.leases()).unwrap_or_default();
            let row = |l: shellglow_core::servers::LeaseInfo| crate::PeerRow {
                can_reserve: !kept.iter().any(|r| r.mac == l.mac && r.ip == l.ip),
                state: i32::from(l.taken),
                last: self.say("lease-until", &crate::sides::clock(l.until), "").into(),
                when: "".into(),
                times: 0,
                ip: l.ip.to_string().into(),
                address: l.mac.into(),
            };
            leases.into_iter().map(row).collect()
        } else {
            self.peer_rows(running.map(|h| h.peers()).unwrap_or_default())
        };
        let same = a.get_peers().row_count() == rows.len()
            && rows.iter().zip(a.get_peers().iter()).all(|(x, y)| *x == y);
        if !same {
            a.set_peers(model(rows));
        }
        if !dhcp {
            return;
        }
        let list: Vec<PlainRow> = kept
            .iter()
            .map(|r| PlainRow {
                id: r.mac.as_str().into(),
                title: r.mac.as_str().into(),
                detail: r.ip.to_string().into(),
                ..PlainRow::default()
            })
            .collect();
        if a.get_reservations().row_count() != list.len()
            || !list.iter().zip(a.get_reservations().iter()).all(|(x, y)| *x == y)
        {
            a.set_reservations(model(list));
        }
    }
    /// Keep an address for a device.
    pub fn reserve(&self, mac: &str, ip: &str) {
        match self.core.reserve(mac, ip) {
            Ok(_) => {
                self.toast(&self.say("reserved", mac.trim(), ip.trim()), 0);
                self.api().set_reserved(self.api().get_reserved().wrapping_add(1));
            }
            Err(e) => self.toast_error(&e),
        }
        self.refresh_peers();
    }
    pub fn unreserve(&self, mac: &str) {
        if let Err(e) = self.core.unreserve(mac) {
            self.toast_error(&e);
        }
        self.refresh_peers();
    }
    /// Copy the fingerprint a client is asked to check.
    pub fn server_copy_key(&self, id: &str) {
        let kind = setup::KINDS.iter().find(|(k, _)| k.name() == id).map(|(k, _)| *k);
        if let Some(h) = kind.and_then(|k| self.core.servers.get(k))
            && let Some(print) = h.host_key_fingerprint()
        {
            self.copy(print);
        }
    }
    /// Measure the network to another Shellglow whose speed test runs.
    pub fn speed_test(&self, target: &str) {
        let target = target.trim().to_string();
        if target.is_empty() {
            return;
        }
        self.api().set_speed_busy(true);
        let to = target.clone();
        let work =
            async move { shellglow_core::servers::measure_to(&to, std::time::Duration::from_secs(5)).await };
        self.spawn(work, move |ui, r| {
            ui.api().set_speed_busy(false);
            match r {
                Ok(t) => {
                    let text = ui.say("speed-result", &format!("{:.1}", t.mbit_per_s()), &target);
                    let old: String = ui.api().get_server_log().into();
                    ui.api().set_server_log(format!("{text}\n{old}").trim_end().into());
                    ui.toast(&text, 0);
                }
                Err(e) => ui.toast_error(&e),
            }
        });
    }
    fn peer_rows(&self, peers: Vec<shellglow_core::servers::Peer>) -> Vec<crate::PeerRow> {
        peers
            .into_iter()
            .map(|p| crate::PeerRow {
                address: p.address.into(),
                state: match p.state {
                    shellglow_core::servers::PeerState::Gone => 0,
                    shellglow_core::servers::PeerState::Connected => 1,
                    shellglow_core::servers::PeerState::Answered => 2,
                    shellglow_core::servers::PeerState::Unanswered => 3,
                    shellglow_core::servers::PeerState::Heard => 4,
                },
                last: p.last.into(),
                when: crate::sides::clock(p.seen).into(),
                times: i32::try_from(p.times).unwrap_or(i32::MAX),
                ip: "".into(),
                can_reserve: false,
            })
            .collect()
    }
    /// Enable a server, or disable it (which also stops it).
    pub fn server_enable(&self, id: &str, on: bool) {
        let Some((kind, key)) = setup::KINDS.iter().find(|(k, _)| k.name() == id).copied() else { return };
        let set = |key: &str, v: bool| self.core.settings.set(key, shellglow_policy::Value::Bool(v));
        let done = if on {
            set("servers.enabled", true).and_then(|()| set(key, true))
        } else if key == "servers.enabled" {
            Ok(())
        } else {
            set(key, false)
        };
        if let Err(e) = done {
            self.toast_error(&e);
        }
        if !on {
            self.stop_server(kind);
        }
        self.refresh_servers();
    }
    pub fn server_network(&self, on: bool) {
        if let Err(e) =
            self.core.settings.set("servers.allow_non_loopback", shellglow_policy::Value::Bool(on))
        {
            self.toast_error(&e);
        }
        if !on {
            // They stop from here on, and the firewall closes behind them (ADR 0024).
            self.spawn(self.core.servers.turn_others_away(), |ui, closed| ui.firewall_closed(closed.is_ok()));
        }
        self.refresh_servers();
        self.check_firewall();
    }
    /// The server's name as the page shows it.
    fn server_title(&self, kind: ServerKind) -> String {
        match kind {
            ServerKind::Cron => self.say("scheduler", "", ""),
            ServerKind::Iperf => self.say("speed-test", "", ""),
            k => k.name().to_string(),
        }
    }
    /// Whether other computers can reach a running server, in words; true when it needs the person's attention.
    fn reach(&self, kind: ServerKind, h: &ServerHandle, network: bool) -> (String, bool) {
        use firewall::System;
        if kind == ServerKind::Cron {
            return (String::new(), false);
        }
        if !h.listens_for_others() {
            // Started before other computers were let connect: it still listens on this computer only.
            return (self.say(if network { "reach-restart" } else { "reach-local" }, "", ""), false);
        }
        let keeper = &self.core.firewall;
        let ports: Vec<String> =
            firewall::openings(kind, h.addr().port()).iter().map(|o| o.words()).collect();
        let ports = ports.join(", ");
        match keeper.known_system() {
            // A rule of the person's own keeps others out: left as it is (ADR 0024).
            _ if keeper.is_blocked(kind) => (self.say("reach-blocked", &ports, ""), true),
            _ if keeper.is_open(kind) => (self.say("reach-open", &ports, ""), false),
            Some(System::None) => (self.say("reach-no-firewall", "", ""), false),
            Some(System::Unmanaged) => (self.say("reach-unmanaged", &ports, ""), true),
            Some(_) => (self.say("reach-closed", "", ""), true),
            None => (String::new(), false),
        }
    }
    /// Stop the server of this kind; the firewall closes behind it (ADR 0024). False when none runs.
    fn stop_server(&self, kind: ServerKind) -> bool {
        let Some(work) = self.core.servers.stop(kind) else { return false };
        self.spawn(work, |ui, closed| ui.firewall_closed(closed.is_ok()));
        true
    }
    /// What happened to the servers by itself.
    pub fn servers_changed(&self, change: Change) {
        self.firewall_closed(change != Change::LeftOpen);
    }
    fn firewall_closed(&self, closed: bool) {
        if !closed {
            self.toast(&self.say("fw-still-open", "", ""), 1);
        }
        self.refresh_servers();
    }
    /// Close what an earlier run left open in the firewall (it ended without closing it). Asked at start, and only
    /// then (ADR 0024).
    pub fn clean_firewall(&self) {
        let keeper = self.core.firewall.clone();
        if !keeper.has_leftovers() {
            return;
        }
        self.toast(&self.say("fw-cleaning", "", ""), 0);
        let work = async move { tokio::task::spawn_blocking(move || keeper.clean_leftovers()).await.ok() };
        self.spawn(work, |ui, cleaned| {
            if !matches!(cleaned, Some(Ok(()))) {
                ui.toast(&ui.say("fw-still-open", "", ""), 1);
            }
        });
    }
    /// What the firewall does with the servers. Finding out takes a moment, so it is asked only when the page opens
    /// or the switch changes.
    pub fn check_firewall(&self) {
        use firewall::System;
        let a = self.api();
        if !a.get_server_network() {
            return;
        }
        a.set_server_firewall(self.say("fw-checking", "", "").into());
        a.set_server_firewall_fix(false);
        let keeper = self.core.firewall.clone();
        let work = move || (keeper.system(), keeper.check());
        let run = self.begin_run("firewall");
        self.spawn(async move { tokio::task::spawn_blocking(work).await.ok() }, move |ui, found| {
            if !ui.is_newest("firewall", run) {
                return;
            }
            let a = ui.api();
            let Some((system, reading)) = found else {
                a.set_server_firewall("".into());
                return;
            };
            let (word, warn) = match (system, reading) {
                (_, Some(r)) if r.public_only => ("fw-public", true),
                (_, Some(r)) if r.organisation => ("fw-organisation", true),
                (System::None, _) => ("fw-none", false),
                (System::Unmanaged, _) => ("fw-unmanaged", true),
                _ => ("fw-opens", false),
            };
            a.set_server_firewall(ui.say(word, "", "").into());
            a.set_server_firewall_fix(warn);
            a.set_server_firewall_wide(reading.is_some_and(|r| r.wide > 0));
            ui.refresh_servers();
        });
    }
    /// Take away the older rule that let other computers reach every port of Shellglow; Windows asks for an
    /// administrator's yes first.
    pub fn firewall_tidy(&self) {
        let keeper = self.core.firewall.clone();
        self.api().set_server_firewall_busy(true);
        let work = async move { tokio::task::spawn_blocking(move || keeper.remove_wide()).await.ok() };
        self.spawn(work, |ui, r| {
            ui.api().set_server_firewall_busy(false);
            match r {
                Some(Ok(())) => ui.toast(&ui.say("fw-wide-done", "", ""), 0),
                _ => ui.toast(&ui.say("fw-no", "", ""), 1),
            }
            ui.check_firewall();
        });
    }
    pub fn server_folder(&self) {
        self.spawn(crate::outside::pick_folder(), |ui, p| {
            if let Some(p) = p {
                let mut f = ui.api().get_server_form();
                f.folder = p.to_string_lossy().into_owned().into();
                ui.api().set_server_form(f);
            }
        });
    }
    pub fn server_toggle(&self, id: &str) {
        let Some((kind, _)) = setup::KINDS.iter().find(|(k, _)| k.name() == id).copied() else { return };
        if self.core.servers.is_starting(kind) || self.stop_server(kind) {
            return;
        }
        let f = self.api().get_server_form();
        let guard = setup::guard(&self.core.settings);
        let wanted = setup::Wanted {
            folder: f.folder.into(),
            password: Secret::new(f.password.as_str()),
            port: f.port.into(),
            stratum: f.stratum.into(),
            writes: f.writes,
            list: f.list.into(),
            reservations: if kind == ServerKind::Dhcp {
                match self.core.dhcp_reservations() {
                    Ok(list) => list,
                    Err(e) => return self.toast_error(&e),
                }
            } else {
                Vec::new()
            },
            dhcp: setup::WantedRange {
                server: f.server.into(),
                first: f.first.into(),
                last: f.last.into(),
                mask: f.mask.into(),
                router: f.router.into(),
                dns: f.dns.into(),
                minutes: f.minutes.into(),
            },
        };
        let cfg = match setup::prepare(kind, wanted, &guard) {
            Ok(cfg) => cfg,
            Err(problem) => {
                let word = match problem {
                    setup::Problem::Folder => "no-folder",
                    setup::Problem::Port => "bad-port",
                    setup::Problem::Network => "dhcp-network",
                    setup::Problem::Address => "bad-address",
                    setup::Problem::Stratum => "bad-stratum",
                };
                return self.toast(&self.say(word, "", ""), 1);
            }
        };
        let keeper = &self.core.firewall;
        let shared = !cfg.bind.to_canonical().is_loopback();
        let port = cfg.port;
        if shared
            && keeper.known_system().is_some_and(firewall::System::is_managed)
            && let Some(ports) = Some(firewall::openings(kind, port)).filter(|o| !o.is_empty())
        {
            let words: Vec<String> = ports.iter().map(firewall::Opening::words).collect();
            self.toast(&self.say("fw-asking", &words.join(", "), ""), 0);
        }
        let Some(work) = self.core.servers.start(cfg) else { return };
        // Also when the window that asked has closed by then: someone has to show what the server does.
        self.spawn_kept(work, move |ui, r| {
            match r {
                Err(NotStarted::Firewall(t)) => {
                    let word = match t {
                        firewall::Trouble::SaidNo => "fw-said-no",
                        firewall::Trouble::NotAllowed => "fw-not-allowed",
                        firewall::Trouble::Failed => "fw-failed",
                    };
                    ui.toast(&ui.say(word, &ui.server_title(kind), ""), 2);
                }
                Err(NotStarted::Server(e)) => ui.toast_error(&e),
                Ok(h) => {
                    let mut events = h.subscribe();
                    ui.core.runtime.spawn(async move {
                        use tokio::sync::broadcast::error::RecvError;
                        loop {
                            let e = match events.recv().await {
                                Ok(e) => e,
                                Err(RecvError::Lagged(_)) => continue,
                                Err(RecvError::Closed) => return,
                            };
                            let text = match e {
                                ServerEvent::Client { peer, what } => format!("{peer}  {what}"),
                                ServerEvent::Warning(t) | ServerEvent::Error(t) => t,
                                ServerEvent::Reach => {
                                    let _ = slint::invoke_from_event_loop(|| {
                                        crate::ui::with_ui(|ui| ui.refresh_servers());
                                    });
                                    continue;
                                }
                                _ => continue,
                            };
                            let _ = slint::invoke_from_event_loop(move || {
                                crate::ui::with_ui(|ui| {
                                    ui.refresh_peers();
                                    let old: String = ui.api().get_server_log().into();
                                    let keep: Vec<&str> =
                                        std::iter::once(text.as_str()).chain(old.lines()).take(12).collect();
                                    ui.api().set_server_log(keep.join("\n").into());
                                });
                            });
                        }
                    });
                }
            }
            ui.refresh_servers();
        });
        // Its password is in the server now; the form lets go of it.
        let mut f = self.api().get_server_form();
        f.password = "".into();
        self.api().set_server_form(f);
    }
}
