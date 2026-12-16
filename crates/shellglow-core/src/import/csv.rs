// SPDX-License-Identifier: GPL-3.0-only
//! Spreadsheets: comma, semicolon or tab separated, with any column order.

use super::common::{
    Builder, bracket, check_host, check_user, default_label, hidden_hop, parse_hops, parse_port,
    password_warning, protocol_word, set_port, split_host_port, split_user, to_proxy_command,
};
use super::{Imported, is_hidden};
use crate::export::Bundle;
use crate::model::{Host, Protocol, Proxy, Serial, new_id};
use std::collections::HashMap;
use zeroize::Zeroizing;

/// What a column of the spreadsheet means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    Folder,
    Name,
    Type,
    Host,
    User,
    Port,
    KeyFile,
    Command,
    ProxyType,
    ProxyHost,
    ProxyUser,
    ProxyPort,
    ProxyCommand,
    KeyCertificate,
    HostCertificate,
    GatewayHost,
    GatewayUser,
    GatewayPort,
    Tags,
    Notes,
    /// Recognised only so it can be left out, with a warning.
    Password,
}

impl Column {
    /// The columns an export writes, in order, with their headings.
    pub const ALL: [(Column, &'static str); 20] = [
        (Column::Folder, "folder"),
        (Column::Name, "name"),
        (Column::Type, "type"),
        (Column::Host, "host"),
        (Column::User, "user"),
        (Column::Port, "port"),
        (Column::KeyFile, "key file"),
        (Column::Command, "command"),
        (Column::ProxyType, "proxy type"),
        (Column::ProxyHost, "proxy host"),
        (Column::ProxyUser, "proxy user"),
        (Column::ProxyPort, "proxy port"),
        (Column::ProxyCommand, "proxy cmd"),
        (Column::KeyCertificate, "key certificate"),
        (Column::HostCertificate, "host certificate"),
        (Column::GatewayHost, "gateway host"),
        (Column::GatewayUser, "gateway user"),
        (Column::GatewayPort, "gateway port"),
        (Column::Tags, "tags"),
        (Column::Notes, "notes"),
    ];

    fn from_heading(heading: &str) -> Option<Self> {
        let word: String =
            heading.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        Some(match word.as_str() {
            "folder" | "folders" | "group" | "groups" | "path" | "category" => Self::Folder,
            "name" | "label" | "title" | "session" | "sessionname" | "alias" => Self::Name,
            "type" | "protocol" | "sessiontype" | "connectiontype" => Self::Type,
            "host" | "hostname" | "address" | "ip" | "ipaddress" | "server" | "remotehost" => Self::Host,
            "user" | "username" | "login" | "loginname" | "remoteuser" => Self::User,
            "port" | "portnumber" => Self::Port,
            "keyfile" | "key" | "privatekey" | "privatekeyfile" | "keypath" | "identityfile" | "sshkey" => {
                Self::KeyFile
            }
            "command" | "cmd" | "startupcommand" | "remotecommand" | "executecommand" => Self::Command,
            "proxytype" => Self::ProxyType,
            "proxyhost" | "proxy" => Self::ProxyHost,
            "proxyuser" | "proxyusername" => Self::ProxyUser,
            "proxyport" => Self::ProxyPort,
            "proxycmd" | "proxycommand" => Self::ProxyCommand,
            "keycertificate" | "keycert" | "certificate" | "certificatefile" => Self::KeyCertificate,
            "hostcertificate" | "hostcert" => Self::HostCertificate,
            "gateway" | "gatewayhost" | "jump" | "jumphost" | "proxyjump" | "bastion" => Self::GatewayHost,
            "gatewayuser" | "jumpuser" => Self::GatewayUser,
            "gatewayport" | "jumpport" => Self::GatewayPort,
            "tags" | "tag" | "labels" => Self::Tags,
            "notes" | "note" | "comment" | "comments" | "description" => Self::Notes,
            "password" | "passwd" | "pass" | "passphrase" | "secret" | "proxypassword"
            | "gatewaypassword" | "proxypass" | "gatewaypass" => Self::Password,
            _ => return None,
        })
    }
}

/// Which column is what. Change it with [`Mapping::remap`] before importing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub delimiter: char,
    /// The first row names the columns.
    pub has_header: bool,
    pub columns: Vec<Option<Column>>,
    /// The first row's text, to show next to each choice.
    pub headings: Vec<String>,
}

impl Mapping {
    /// Say what a column means. A meaning belongs to one column, so it is taken from any other.
    pub fn remap(&mut self, index: usize, meaning: Option<Column>) {
        if meaning.is_some() {
            self.columns.iter_mut().filter(|c| **c == meaning).for_each(|c| *c = None);
        }
        if index >= self.columns.len() {
            self.columns.resize(index + 1, None);
        }
        if let Some(slot) = self.columns.get_mut(index) {
            *slot = meaning;
        }
    }
}

type Row = Vec<Zeroizing<String>>;

/// A first line `sep=;` is how some spreadsheets announce their separator.
fn body(text: &str) -> (&str, Option<char>) {
    let text = text.trim_start_matches('\u{FEFF}');
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let mark = first.trim_end_matches('\r').strip_prefix("sep=").and_then(|s| s.chars().next());
    if mark.is_some() { (rest, mark) } else { (text, None) }
}

/// Rows of cells, each wiped when dropped, since a sheet may hold passwords.
fn rows(text: &str, delimiter: char) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut row: Row = Vec::new();
    // A cell never outgrows its line, except a quoted one, which moves to a bigger buffer by hand.
    let mut cell = Zeroizing::new(String::with_capacity(64));
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let push = |cell: &mut Zeroizing<String>, c: char| {
        if cell.len() + c.len_utf8() > cell.capacity() {
            let mut grown = Zeroizing::new(String::with_capacity(cell.capacity() * 2));
            grown.push_str(cell);
            *cell = grown;
        }
        cell.push(c);
    };
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                push(&mut cell, '"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if quoted => push(&mut cell, c),
            '\r' => {}
            '\n' => {
                row.push(std::mem::replace(&mut cell, Zeroizing::new(String::with_capacity(64))));
                rows.push(std::mem::take(&mut row));
            }
            c if c == delimiter => {
                row.push(std::mem::replace(&mut cell, Zeroizing::new(String::with_capacity(64))));
            }
            c => push(&mut cell, c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// Guess the separator and the columns from a sheet (or only its first line).
pub fn detect_columns(text: &str) -> Mapping {
    let (text, mark) = body(text);
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
    let delimiter = mark.unwrap_or_else(|| {
        let mut in_quotes = false;
        let mut counts = [(',', 0usize), (';', 0), ('\t', 0)];
        for c in first.chars() {
            if c == '"' {
                in_quotes = !in_quotes;
            } else if !in_quotes {
                counts.iter_mut().filter(|(d, _)| *d == c).for_each(|(_, n)| *n += 1);
            }
        }
        // The first of the equal ones wins, so a lone column falls back to a comma.
        counts.iter().rev().max_by_key(|(_, n)| *n).map_or(',', |(d, _)| *d)
    });
    let headings: Row = rows(first, delimiter).into_iter().next().unwrap_or_default();
    let mut columns = meanings(&headings);
    let known = columns.iter().flatten().count();
    let has_header = columns.contains(&Some(Column::Host)) && known >= 2.min(headings.len());
    if !has_header {
        columns.iter_mut().for_each(|c| *c = None);
    }
    // Without a header the first row is data, which may be private.
    let headings =
        if has_header { headings.iter().map(|h| h.trim().to_string()).collect() } else { Vec::new() };
    Mapping { delimiter, has_header, columns, headings }
}

/// What each heading says its column holds, the first of two that say the same.
fn meanings(headings: &Row) -> Vec<Option<Column>> {
    let mut columns: Vec<Option<Column>> = Vec::new();
    for heading in headings {
        let found = Column::from_heading(heading);
        let taken = found.is_some_and(|c| c != Column::Password && columns.contains(&Some(c)));
        columns.push(found.filter(|_| !taken));
    }
    columns
}

/// A sheet a person is choosing the columns of. Its text may hold passwords, so it is wiped when dropped and
/// never written out, not even by `Debug`.
pub struct Sheet {
    text: Zeroizing<String>,
    pub mapping: Mapping,
    /// The first row, and for each column the first thing written in it below that row.
    first: Row,
    below: Row,
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sheet").field("columns", &self.mapping.columns).finish_non_exhaustive()
    }
}

impl Sheet {
    /// Further columns are left out: a list of hosts doesn't have so many.
    const MOST: usize = 100;

    /// Guess what the columns hold. Without an address among them the sheet can't be imported yet, and the
    /// rest of the guess is kept for the person to complete.
    pub fn read(text: &str) -> Self {
        let mut mapping = detect_columns(text);
        let mut first = Row::new();
        let mut below = Row::new();
        for (n, row) in rows(body(text).0, mapping.delimiter).into_iter().enumerate() {
            let wide = row.len().min(Self::MOST).max(below.len());
            below.resize(wide, Zeroizing::default());
            if n == 0 {
                first = row;
                continue;
            }
            for (known, cell) in below.iter_mut().zip(row) {
                if known.trim().is_empty() {
                    *known = cell;
                }
            }
        }
        first.resize(below.len(), Zeroizing::default());
        if !mapping.has_header {
            let columns = meanings(&first);
            // Headings in another language are words: no address or port is among them.
            let words = !first.iter().any(|c| c.contains(|c: char| c.is_ascii_digit() || ".:@/".contains(c)));
            let data = !below.iter().all(|c| c.is_empty());
            mapping.has_header = columns.iter().any(Option::is_some) || (words && data);
            mapping.columns = columns;
        }
        mapping.columns.resize(below.len(), None);
        let mut sheet = Self { text: Zeroizing::new(text.to_string()), mapping, first, below };
        sheet.set_header(sheet.mapping.has_header);
        sheet
    }

    /// Whether the first row names the columns or is a host like the others.
    pub fn set_header(&mut self, has_header: bool) {
        self.mapping.has_header = has_header;
        let named = self.first.iter().map(|h| h.trim().to_string());
        self.mapping.headings = if has_header { named.collect() } else { Vec::new() };
    }

    /// Whether a column is known to hold the address, which every host needs.
    pub fn has_address(&self) -> bool {
        self.mapping.columns.contains(&Some(Column::Host))
    }

    /// Something from a column, to tell it from the others: its first value, cut short. Nothing from one that
    /// holds passwords, or whose heading sounds like it.
    pub fn example(&self, column: usize) -> String {
        const SECRETS: [&str; 9] =
            ["pass", "secret", "pwd", "token", "senha", "kennwort", "passwort", "segredo", "geheim"];
        let heading = self.mapping.headings.get(column).map(|h| h.to_lowercase()).unwrap_or_default();
        if self.mapping.columns.get(column) == Some(&Some(Column::Password))
            || SECRETS.iter().any(|s| heading.contains(s))
            || heading.contains("mot de p")
        {
            return String::new();
        }
        let first = self.first.get(column).filter(|c| !self.mapping.has_header && !c.trim().is_empty());
        let Some(value) = first.or_else(|| self.below.get(column)) else { return String::new() };
        let line = value.trim().lines().next().unwrap_or_default();
        let mut short: String = line.chars().filter(|c| !c.is_control()).take(40).collect();
        if line.chars().count() > 40 {
            short.push('\u{2026}');
        }
        short
    }

    /// The hosts, with the columns as chosen.
    pub fn import(&self) -> Imported {
        import_csv(&self.text, &self.mapping)
    }
}

/// Read a sheet. Columns the mapping does not name are ignored.
pub fn import_csv(text: &str, mapping: &Mapping) -> Imported {
    let mut b = Builder::default();
    if !mapping.columns.contains(&Some(Column::Host)) {
        b.warn("No column holds the server address. Choose one to import this file.");
        return b.finish();
    }
    // Where each meaning is, worked out once rather than for every cell.
    let mut index: HashMap<Column, usize> = HashMap::new();
    for (at, column) in mapping.columns.iter().enumerate() {
        if let Some(c) = column {
            index.entry(*c).or_insert(at);
        }
    }
    let rows = rows(body(text).0, mapping.delimiter);
    for (number, row) in (1usize..).zip(&rows).skip(usize::from(mapping.has_header)) {
        if let Err(e) = import_row(&mut b, row, mapping, &index) {
            b.warn(format!("Row {number} was left out: {e}."));
        }
    }
    b.finish()
}

fn import_row(
    b: &mut Builder,
    row: &Row,
    mapping: &Mapping,
    index: &HashMap<Column, usize>,
) -> Result<(), String> {
    let cell = |column: Column| -> &str {
        let index = index.get(&column).copied();
        index.and_then(|i| row.get(i)).map(|c| c.trim()).unwrap_or_default()
    };
    let text = |column| Some(cell(column)).filter(|c| !c.is_empty()).map(str::to_string);
    let kind = cell(Column::Type).to_lowercase();
    // Not what is written there: a column chosen by mistake may hold passwords.
    let protocol = protocol_word(&kind).ok_or("its type is not one Shellglow knows")?;
    let mut host = Host { id: new_id(), protocol, ..Host::default() };
    let mut user = text(Column::User);
    let port_cell = cell(Column::Port);
    match protocol {
        Protocol::Serial => {
            let baud = if port_cell.is_empty() { Ok(9600) } else { port_cell.parse() };
            host.serial = Some(Serial {
                port: cell(Column::Host).to_string(),
                baud: baud.map_err(|_| "the speed is not a number".to_string())?,
                data_bits: 8,
                parity: "none".to_string(),
                stop_bits: 1,
                flow: "none".to_string(),
            });
            host.label.clone_from(&host.serial.as_ref().map(|s| s.port.clone()).unwrap_or_default());
        }
        Protocol::Shell
        | Protocol::Wsl
        | Protocol::File
        | Protocol::Browser
        | Protocol::S3
        | Protocol::WebDav
        | Protocol::AzureBlob
        | Protocol::Gcs => {
            host.address = cell(Column::Host).to_string();
        }
        _ => {
            let (inline, rest) = split_user(cell(Column::Host));
            let (address, inline_port) = split_host_port(rest)?;
            check_host(&address)?;
            host.address = address;
            user = user.or_else(|| inline.map(str::to_string));
            let port = if port_cell.is_empty() { inline_port } else { Some(parse_port(port_cell)?) };
            set_port(&mut host, port);
        }
    }
    check_user(user.as_deref().unwrap_or_default())?;
    host.options.username = user;
    if host.label.is_empty() {
        host.label = default_label(&host);
    }
    if let Some(name) = text(Column::Name) {
        host.label = name;
    }
    let label = host.label.clone();
    let has_password = mapping
        .columns
        .iter()
        .zip(row)
        .any(|(column, cell)| *column == Some(Column::Password) && !cell.trim().is_empty());
    if has_password {
        b.warn(password_warning(&label));
    }
    if kind == "raw" {
        host.extra.insert("raw".to_string(), "true".to_string());
    }
    if kind == "ftps" {
        host.extra.insert("security".to_string(), "explicit".to_string());
    }
    host.options.key = b.key(&label, Some(cell(Column::KeyFile)), Some(cell(Column::KeyCertificate)));
    if let Some(path) = text(Column::HostCertificate) {
        host.extra.insert("host_certificate".to_string(), path);
    }
    host.options.command = text(Column::Command);
    host.options.proxy = proxy(&cell)?;
    let gateway_user = text(Column::GatewayUser);
    let gateway_port = cell(Column::GatewayPort);
    let gateway_port = if gateway_port.is_empty() { None } else { Some(parse_port(gateway_port)?) };
    let mut hops = parse_hops(cell(Column::GatewayHost)).map_err(|e| format!("gateway: {e}"))?;
    if let [only] = hops.as_mut_slice() {
        let user = gateway_user.or_else(|| only.options.username.clone());
        *only = hidden_hop(&only.address, gateway_port.or(only.options.port), user.as_deref());
    }
    b.via_hosts(&host.id, hops);
    host.tags = cell(Column::Tags)
        .split([',', ';', '|'])
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    host.notes = cell(Column::Notes).to_string();
    host.group = b.folder_path(cell(Column::Folder));
    b.host(host);
    Ok(())
}

fn proxy<'a>(cell: &impl Fn(Column) -> &'a str) -> Result<Option<Proxy>, String> {
    let command = cell(Column::ProxyCommand);
    if !command.is_empty() {
        return Ok(Some(Proxy::Command { command: to_proxy_command(command) }));
    }
    let host = cell(Column::ProxyHost);
    if host.is_empty() {
        return Ok(None);
    }
    let (host, inline) = split_host_port(host)?;
    check_host(&host)?;
    let port = cell(Column::ProxyPort);
    let port = if port.is_empty() { inline } else { Some(parse_port(port)?) };
    let user = Some(cell(Column::ProxyUser)).filter(|u| !u.is_empty()).map(str::to_string);
    match cell(Column::ProxyType).to_lowercase().as_str() {
        "" | "socks" | "socks5" => {
            Ok(Some(Proxy::Socks5 { host, port: port.unwrap_or(1080), user, password: None }))
        }
        "http" | "https" => Ok(Some(Proxy::Http { host, port: port.unwrap_or(8080), user, password: None })),
        _ => Err("its proxy type is not one Shellglow knows".to_string()),
    }
}

/// A sheet with the headings and one made-up row, for a person to fill in.
pub fn sheet_to_fill() -> String {
    let columns =
        [Column::Folder, Column::Name, Column::Type, Column::Host, Column::User, Column::Port, Column::Tags];
    let heading = |c: &Column| Column::ALL.iter().find(|x| x.0 == *c).map_or("", |x| x.1);
    let head: Vec<&str> = columns.iter().map(heading).collect();
    format!("{}\r\nServers,example,ssh,server.example.com,ana,22,\r\n", head.join(","))
}

/// Write every visible host as a sheet [`import_csv`] can read back.
pub fn export_csv(bundle: &Bundle) -> String {
    let mut out = Column::ALL.map(|(_, heading)| heading).join(",");
    out.push_str("\r\n");
    for host in bundle.hosts.iter().filter(|h| !is_hidden(h)) {
        let cells = Column::ALL.map(|(column, _)| quote(&cell_of(bundle, host, column)));
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

fn quote(cell: &str) -> String {
    // Spreadsheets run a cell that starts like this as a formula.
    let marked;
    let cell = if cell.starts_with(['=', '+', '@', '\t', '\r'])
        || cell.starts_with('-') && cell.parse::<f64>().is_err()
    {
        marked = format!("'{cell}");
        &marked
    } else {
        cell
    };
    let plain = !cell.contains([',', ';', '\t', '"', '\n', '\r']) && cell.trim() == cell;
    if plain { cell.to_string() } else { format!("\"{}\"", cell.replace('"', "\"\"")) }
}

fn cell_of(bundle: &Bundle, host: &Host, column: Column) -> String {
    let options = bundle.effective_options(host);
    let key = || bundle.keys.iter().find(|k| Some(&k.id) == options.key.as_ref());
    let proxy = |kind: &str, host: &str, user: &Option<String>, port: u16| match column {
        Column::ProxyType => kind.to_string(),
        Column::ProxyHost => bracket(host),
        Column::ProxyUser => user.clone().unwrap_or_default(),
        Column::ProxyPort => port.to_string(),
        _ => String::new(),
    };
    let hops: Vec<&Host> =
        options.jump.iter().flatten().filter_map(|id| bundle.hosts.iter().find(|h| h.id == *id)).collect();
    match column {
        Column::Folder => {
            bundle.folder_of(host).iter().map(|n| n.replace(['/', '\\'], "-")).collect::<Vec<_>>().join("/")
        }
        Column::Name => host.label.clone(),
        Column::Type => match host.extra.get("raw") {
            Some(_) if host.protocol == Protocol::Telnet => "raw".to_string(),
            _ if host.protocol == Protocol::Ftp && host.extra.contains_key("ftps") => "ftps".to_string(),
            _ => host.protocol.id().to_string(),
        },
        Column::Host => match &host.serial {
            Some(s) if host.protocol == Protocol::Serial => s.port.clone(),
            _ if host.protocol == Protocol::Browser => host.address.clone(),
            _ => bracket(&host.address),
        },
        Column::User => options.username.unwrap_or_default(),
        Column::Port => match &host.serial {
            Some(s) if host.protocol == Protocol::Serial => s.baud.to_string(),
            _ => options.port.map(|p| p.to_string()).unwrap_or_default(),
        },
        Column::KeyFile => key().and_then(|k| k.path.clone()).unwrap_or_default(),
        Column::Command => options.command.unwrap_or_default(),
        Column::ProxyType | Column::ProxyHost | Column::ProxyUser | Column::ProxyPort => match &options.proxy
        {
            Some(Proxy::Socks5 { host, port, user, .. }) => proxy("socks5", host, user, *port),
            Some(Proxy::Http { host, port, user, .. }) => proxy("http", host, user, *port),
            _ => String::new(),
        },
        Column::ProxyCommand => match options.proxy {
            Some(Proxy::Command { command }) => command,
            _ => String::new(),
        },
        Column::KeyCertificate => key().and_then(|k| k.certificate.clone()).unwrap_or_default(),
        Column::HostCertificate => host.extra.get("host_certificate").cloned().unwrap_or_default(),
        Column::GatewayHost => {
            // One hop has its own user and port columns; several are written in one cell.
            let alone = hops.len() == 1;
            hops.iter()
                .map(|h| {
                    let o = bundle.effective_options(h);
                    let user = o.username.filter(|_| !alone).map(|u| format!("{u}@")).unwrap_or_default();
                    let port = o.port.filter(|_| !alone).map(|p| format!(":{p}")).unwrap_or_default();
                    format!("{user}{}{port}", bracket(&h.address))
                })
                .collect::<Vec<_>>()
                .join(",")
        }
        Column::GatewayUser => match hops.as_slice() {
            [h] => bundle.effective_options(h).username.unwrap_or_default(),
            _ => String::new(),
        },
        Column::GatewayPort => match hops.as_slice() {
            [h] => bundle.effective_options(h).port.map(|p| p.to_string()).unwrap_or_default(),
            _ => String::new(),
        },
        Column::Tags => host.tags.join(", "),
        Column::Notes => host.notes.clone(),
        Column::Password => String::new(),
    }
}
