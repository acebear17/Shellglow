// SPDX-License-Identifier: GPL-3.0-only
//! PuTTY sessions: a Windows registry export, or a file from `~/.putty/sessions`.

use super::Imported;
use super::common::{
    Builder, check_host, check_user, clean, decode_text, hidden_hop, parse_forward, parse_hops,
    password_warning, percent_decode, set_port, split_host_port, split_user, to_proxy_command,
};
use crate::model::{ForwardKind, Host, Id, Protocol, Proxy, Serial, new_id};
use std::collections::HashMap;
use zeroize::Zeroizing;

type Values = HashMap<String, Zeroizing<String>>;

/// Read a `.reg` export of PuTTY's sessions (UTF-16 or ASCII).
pub fn import_putty_registry(bytes: &[u8]) -> Imported {
    let mut b = Builder::default();
    let text = decode_text(bytes);
    let mut current: Option<(String, Values)> = None;
    for line in text.lines().map(str::trim) {
        if let Some(path) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if let Some((name, values)) = current.take() {
                session(&mut b, &name, &values);
            }
            // A removed key is written as `[-HKEY...]`.
            current = path
                .split_once("\\Sessions\\")
                .filter(|(root, name)| !root.starts_with('-') && !name.is_empty())
                .map(|(_, name)| (percent_decode(name), Values::new()));
            if path.ends_with("\\SshHostKeys") {
                b.warn("Saved server keys were not imported; servers will be checked again.");
            }
        } else if let Some((_, values)) = &mut current
            && let Some((key, value)) = registry_value(line)
        {
            values.insert(key, value);
        }
    }
    if let Some((name, values)) = current {
        session(&mut b, &name, &values);
    }
    b.finish()
}

/// Read one file from `~/.putty/sessions`; its name is the session's name.
pub fn import_putty_session(file_name: &str, text: &str) -> Imported {
    let mut b = Builder::default();
    let values: Values = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), Zeroizing::new(v.trim_end().to_string())))
        .collect();
    session(&mut b, &percent_decode(file_name), &values);
    b.finish()
}

/// `"Name"="text"` or `"Name"=dword:00000016`.
fn registry_value(line: &str) -> Option<(String, Zeroizing<String>)> {
    let (key, value) = line.strip_prefix('"')?.split_once("\"=")?;
    if let Some(hex) = value.strip_prefix("dword:") {
        return Some((key.to_string(), Zeroizing::new(u32::from_str_radix(hex, 16).ok()?.to_string())));
    }
    let quoted = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut text = Zeroizing::new(String::with_capacity(quoted.len()));
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        text.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
    }
    Some((key.to_string(), text))
}

fn session(b: &mut Builder, name: &str, values: &Values) {
    let get = |k: &str| values.get(k).map(|v| v.trim()).unwrap_or_default();
    let number = |k: &str| get(k).parse::<u32>().ok();
    let yes = |k: &str| (number(k) == Some(1)).then_some(true);
    let name = clean(name);
    // The template every new session starts from.
    if name == "Default Settings" {
        return;
    }
    let kind = get("Protocol").to_lowercase();
    let protocol = match kind.as_str() {
        "" | "ssh" => Protocol::Ssh,
        "telnet" | "raw" => Protocol::Telnet,
        "rlogin" => Protocol::Rlogin,
        "serial" => Protocol::Serial,
        other => {
            b.warn(format!("{name}: connections of this kind ({other}) are not supported."));
            return;
        }
    };
    let mut host = Host { id: new_id(), label: name.clone(), protocol, ..Host::default() };
    if protocol == Protocol::Serial {
        host.serial = Some(serial(values));
    } else {
        let (user, rest) = split_user(get("HostName"));
        match split_host_port(rest).and_then(|(address, _)| check_host(&address).map(|()| address)) {
            Ok(address) => host.address = address,
            Err(e) => {
                b.warn(format!("{name} was left out: {e}."));
                return;
            }
        }
        set_port(&mut host, get("PortNumber").parse().ok());
        host.options.username = Some(get("UserName"))
            .filter(|u| !u.is_empty())
            .or(user)
            .filter(|u| check_user(u).is_ok())
            .map(str::to_string);
    }
    if kind == "raw" {
        host.extra.insert("raw".to_string(), "true".to_string());
    }
    if ["Password", "ProxyPassword"].iter().any(|k| !get(k).is_empty()) {
        b.warn(password_warning(&name));
    }
    host.options.key = b.key(&name, Some(get("PublicKeyFile")), Some(get("DetachedCertificate")));
    host.options.compression = yes("Compression");
    host.options.agent_forwarding = yes("AgentFwd");
    host.options.x11_forwarding = yes("X11Forward");
    let text = |k: &str| Some(get(k)).filter(|v| !v.is_empty()).map(str::to_string);
    host.options.term = text("TerminalType").filter(|t| t != "xterm");
    host.options.charset = text("LineCodePage").filter(|c| !c.eq_ignore_ascii_case("utf-8"));
    if let Some(c) = &host.options.charset {
        b.warn(format!(
            "{name}: Shellglow shows every terminal as UTF-8, so its character set {c} isn't used."
        ));
    }
    host.options.command = text("RemoteCommand");
    if number("BackspaceIsDelete") == Some(0) {
        host.options.backspace_is_ctrl_h = Some(true);
    }
    let ping = number("PingInterval")
        .unwrap_or(0)
        .saturating_mul(60)
        .saturating_add(number("PingIntervalSecs").unwrap_or(0).min(59));
    host.options.keepalive_secs = Some(ping).filter(|p| *p > 0);
    proxy(b, &mut host, values);
    forwards(b, &host.id, &name, get("PortForwardings"));
    // KiTTY keeps a folder for each session.
    host.group = Some(get("Folder")).filter(|f| *f != "Default").and_then(|f| b.folder_path(f));
    b.host(host);
}

fn serial(values: &Values) -> Serial {
    let number = |k: &str| values.get(k).and_then(|v| v.trim().parse::<u32>().ok());
    Serial {
        port: values.get("SerialLine").map(|v| v.trim().to_string()).unwrap_or_default(),
        baud: number("SerialSpeed").unwrap_or(9600),
        data_bits: number("SerialDataBits").and_then(|n| u8::try_from(n).ok()).unwrap_or(8),
        parity: match number("SerialParity") {
            Some(1) => "odd",
            Some(2) => "even",
            _ => "none",
        }
        .to_string(),
        // PuTTY counts in half bits.
        stop_bits: if number("SerialStopHalfbits") == Some(4) { 2 } else { 1 },
        flow: match number("SerialFlowControl") {
            Some(1) => "software",
            Some(2 | 3) => "hardware",
            _ => "none",
        }
        .to_string(),
    }
}

fn proxy(b: &mut Builder, host: &mut Host, values: &Values) {
    let get = |k: &str| values.get(k).map(|v| v.trim()).unwrap_or_default();
    let method = get("ProxyMethod").parse::<u32>().unwrap_or(0);
    let name = host.label.clone();
    let address = get("ProxyHost").to_string();
    let port = get("ProxyPort").parse::<u16>().ok().filter(|p| *p > 0);
    let user = Some(get("ProxyUsername")).filter(|u| !u.is_empty()).map(str::to_string);
    if method != 0 && method != 5 && check_host(&address).is_err() {
        b.warn(format!("{name}: its proxy has no usable address and was left out."));
        return;
    }
    match method {
        0 => {}
        2 => {
            host.options.proxy =
                Some(Proxy::Socks5 { host: address, port: port.unwrap_or(1080), user, password: None });
        }
        3 => {
            host.options.proxy =
                Some(Proxy::Http { host: address, port: port.unwrap_or(80), user, password: None });
        }
        5 => {
            let command = to_proxy_command(get("ProxyTelnetCommand"));
            if command.contains("%pass") || command.contains("%proxypass") {
                b.warn(format!("{name}: its proxy command uses a saved password and was left out."));
            } else if !command.is_empty() {
                host.options.proxy = Some(Proxy::Command { command });
            }
        }
        6..=8 => {
            let hop = parse_hops(&address).ok().and_then(|hops| hops.into_iter().next());
            let hop = hop.unwrap_or_else(|| hidden_hop(&address, None, None));
            let user = user.or(hop.options.username);
            b.via_hosts(&host.id, vec![hidden_hop(&hop.address, port.or(hop.options.port), user.as_deref())]);
        }
        _ => b.warn(format!("{name}: its kind of proxy is not supported and was left out.")),
    }
}

/// `L8080=host:80,R9000=localhost:22,D1080=`, each maybe starting with `4` or `6`.
fn forwards(b: &mut Builder, host: &Id, name: &str, list: &str) {
    for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let item = item.trim_start_matches(['4', '6']);
        let (source, target) = item.split_once('=').unwrap_or((item, ""));
        let mut chars = source.chars();
        let kind = match chars.next() {
            Some('L') => ForwardKind::Local,
            Some('R') => ForwardKind::Remote,
            Some('D') => ForwardKind::Dynamic,
            _ => {
                b.warn(format!("{name}: a port forward could not be read and was left out."));
                continue;
            }
        };
        // PuTTY writes a dynamic forward as `D1080=` or, in older versions, `L1080=D`.
        let kind = if target == "D" { ForwardKind::Dynamic } else { kind };
        let spec = match kind {
            ForwardKind::Dynamic => chars.as_str().to_string(),
            _ => format!("{}:{target}", chars.as_str()),
        };
        match parse_forward(kind, &spec) {
            Ok(mut f) => {
                f.host = host.clone();
                b.out.forwards.push(f);
            }
            Err(e) => b.warn(format!("{name}: a port forward was left out: {e}.")),
        }
    }
}
