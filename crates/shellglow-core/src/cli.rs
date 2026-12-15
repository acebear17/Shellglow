// SPDX-License-Identifier: GPL-3.0-only
//! The command line, the quick-connect box, and links to share. Error messages never repeat a part of the
//! text that could hold a password.

use crate::import::{
    bracket, check_host, check_user, default_label, key_for, parse_forward, parse_hops, parse_port,
    percent_decode, set_port, split_host_port, split_user, to_proxy_command, tokens,
};
use crate::model::{Forward, ForwardKind, Host, Key, Protocol, Proxy, Serial, new_id};
use crate::{Error, Result, words};
use std::path::PathBuf;

pub const HELP: &str = "\
Shellglow - SSH and terminal workspace

Usage:
  shellglow [options]
  shellglow <script file>            run a saved script
  shellglow <host.shellglow>         import a shared host
  shellglow ssh user@host -p port    connect (also sftp, ftp, telnet, rlogin, mosh, vnc, rdp, serial)
  shellglow ssh://user@host:port     connect

What to do (one at a time):
  --exec <command>                   run a command in a local tab
  --new-tab <command>                open a tab running a command
  --open <host label>                open a saved host
  --connect <address>                connect without saving
  --run-macro <name>                 run a macro
  --open-folder <folder>             open a local tab in a folder
  --edit <file>                      edit a file
  --view <image>                     view a picture
  --compare-files <a> <b>            compare two files
  --compare-folders <a> <b>          compare two folders
  --import <file>                    import hosts
  --export <file>                    export hosts
  --help, --version

Options:
  --hidden                           start without showing the window
  --profile <folder>                 keep settings in this folder
  --dpi <96-240>                     screen density
  --screenshot <file.png>            save a picture of the window, then quit
  --startup-probe                    print how long starting took, then quit
";

/// What the program was asked to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Action {
    /// Open the window.
    #[default]
    Open,
    RunScript(PathBuf),
    Exec(String),
    NewTab(String),
    OpenHost(String),
    RunMacro(String),
    OpenFolder(PathBuf),
    Edit(PathBuf),
    View(PathBuf),
    CompareFiles(PathBuf, PathBuf),
    CompareFolders(PathBuf, PathBuf),
    Import(PathBuf),
    Export(PathBuf),
    Connect(Box<QuickConnect>),
    Help,
    Version,
}

/// The whole command line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cli {
    pub action: Action,
    pub hidden: bool,
    pub profile: Option<PathBuf>,
    pub dpi: Option<u16>,
    pub screenshot: Option<PathBuf>,
    pub startup_probe: bool,
}

/// A connection typed by hand. Nothing in it is saved until the person asks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickConnect {
    pub host: Host,
    /// Hosts to go through; `host.options.jump` holds their ids.
    pub hops: Vec<Host>,
    /// Keys named with `-i`; `host.options.key` holds the id.
    pub keys: Vec<Key>,
    pub forwards: Vec<Forward>,
    /// What was left out, such as a password in a link.
    pub warnings: Vec<String>,
}

const FLAGS: [&str; 4] = ["--help", "--version", "--hidden", "--startup-probe"];
const WITH_VALUE: [&str; 15] = [
    "--exec",
    "--new-tab",
    "--open",
    "--connect",
    "--run-macro",
    "--open-folder",
    "--edit",
    "--view",
    "--compare-files",
    "--compare-folders",
    "--import",
    "--export",
    "--profile",
    "--dpi",
    "--screenshot",
];
const COMMANDS: [&str; 10] =
    ["ssh", "sftp", "ftp", "ftps", "telnet", "rlogin", "mosh", "vnc", "rdp", "serial"];

fn invalid(text: impl Into<String>) -> Error {
    Error::Invalid(words::say(&text.into()))
}

// The local provider forbids parent components. On Unix preserve the meaning of
// symlinks before ".." by resolving the existing path, never by dropping pairs.
fn compare_path(value: String) -> Result<PathBuf> {
    let path = std::path::absolute(value)?;
    if path.components().any(|c| c == std::path::Component::ParentDir) {
        return path.canonicalize().map_err(|e| Error::Invalid(format!("{} · {e}", path.display())));
    }
    Ok(path)
}

impl Cli {
    /// Read the arguments that follow the program's name.
    pub fn parse<S: Into<String>>(args: impl IntoIterator<Item = S>) -> Result<Self> {
        let mut cli = Self::default();
        let mut action: Option<(String, Action)> = None;
        let mut args = args.into_iter().map(Into::into).peekable();
        while let Some(arg) = args.next() {
            if !arg.starts_with('-') {
                // After `ssh` and the like, everything belongs to the connection.
                let whole = COMMANDS.contains(&arg.to_lowercase().as_str());
                let rest: Vec<String> = if whole { args.by_ref().collect() } else { Vec::new() };
                choose(&mut action, "a file or address", positional(&arg, &rest)?)?;
                continue;
            }
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) if arg.starts_with("--") => (name.to_string(), Some(value.to_string())),
                _ => (arg, None),
            };
            let name = match name.as_str() {
                "-h" | "-?" => "--help",
                "-V" => "--version",
                other => other,
            };
            if FLAGS.contains(&name) && inline.is_some() {
                return Err(invalid(words::fill("{} does not take a value", &[name])));
            }
            let mut inline = inline;
            let mut value = |what: &str| -> Result<String> {
                let given = match inline.take() {
                    Some(v) => Some(v),
                    // A missing value must not swallow the next option.
                    None => args.next_if(|a| !is_option(a)),
                };
                given
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| invalid(words::fill("{} needs {}", &[name, &words::say(what)])))
            };
            let chosen = match name {
                "--hidden" => {
                    cli.hidden = true;
                    continue;
                }
                "--startup-probe" => {
                    cli.startup_probe = true;
                    continue;
                }
                "--profile" => {
                    cli.profile = Some(value("a folder")?.into());
                    continue;
                }
                "--dpi" => {
                    let dpi = value("a number from 96 to 240")?.parse::<u16>().ok();
                    let dpi = dpi.filter(|d| (96..=240).contains(d));
                    cli.dpi = Some(dpi.ok_or_else(|| invalid("--dpi must be a number from 96 to 240"))?);
                    continue;
                }
                "--screenshot" => {
                    let path = PathBuf::from(value("a .png file")?);
                    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                        return Err(invalid("--screenshot needs a file that ends in .png"));
                    }
                    cli.screenshot = Some(path);
                    continue;
                }
                "--exec" => Action::Exec(value("a command")?),
                "--new-tab" => Action::NewTab(value("a command")?),
                "--open" => Action::OpenHost(value("the name of a host")?),
                "--connect" => Action::Connect(Box::new(parse_quick_connect(&value("an address")?)?)),
                "--run-macro" => Action::RunMacro(value("the name of a macro")?),
                "--open-folder" => Action::OpenFolder(value("a folder")?.into()),
                "--edit" => Action::Edit(value("a file")?.into()),
                "--view" => Action::View(value("a picture")?.into()),
                "--compare-files" => Action::CompareFiles(
                    compare_path(value("two files")?)?,
                    compare_path(value("two files")?)?,
                ),
                "--compare-folders" => Action::CompareFolders(
                    compare_path(value("two folders")?)?,
                    compare_path(value("two folders")?)?,
                ),
                "--import" => Action::Import(value("a file")?.into()),
                "--export" => Action::Export(value("a file")?.into()),
                "--help" => Action::Help,
                "--version" => Action::Version,
                other => return Err(invalid(unknown(other))),
            };
            choose(&mut action, name, chosen)?;
        }
        if let Some((_, chosen)) = action {
            cli.action = chosen;
        }
        Ok(cli)
    }
}

/// The options a copy reopened after an update keeps: which profile and what size, never an action (a
/// script, a macro or an export isn't done twice). The profile folder is made absolute, as the new copy may
/// start in another folder.
#[must_use]
pub fn kept_options(args: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    const KEPT: [&str; 2] = ["--profile", "--dpi"];
    let mut kept = Vec::new();
    let mut args = args.into_iter();
    let absolute = |name: &str, value: std::ffi::OsString| {
        if name == "--profile" {
            std::path::absolute(&value).map_or(value, std::path::PathBuf::into_os_string)
        } else {
            value
        }
    };
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        if let Some((name, value)) = text.split_once('=').filter(|(name, _)| KEPT.contains(name)) {
            kept.push(name.into());
            kept.push(absolute(name, value.into()));
        } else if KEPT.contains(&text.as_str())
            && let Some(value) = args.next()
        {
            kept.push(arg);
            kept.push(absolute(&text, value));
        } else if WITH_VALUE.contains(&text.as_str()) {
            // Another option's value (`--exec "--profile=x"`) is never read as an option.
            args.next();
        } else if !text.starts_with("--") {
            // A script or a connection: what follows belongs to it.
            break;
        }
    }
    kept
}

fn is_option(arg: &str) -> bool {
    let name = arg.split('=').next().unwrap_or(arg);
    FLAGS.contains(&name) || WITH_VALUE.contains(&name)
}

/// Help and version win over anything else; two other actions are a mistake.
fn choose(slot: &mut Option<(String, Action)>, name: &str, action: Action) -> Result<()> {
    let wins = |a: &Action| matches!(a, Action::Help | Action::Version);
    match slot {
        Some((_, old)) if wins(old) => Ok(()),
        Some((old, _)) if old == name && !wins(&action) => {
            Err(invalid(words::fill("give {} only once", &[&words::say(name)])))
        }
        Some((old, _)) if !wins(&action) => {
            Err(invalid(words::fill("use {} or {}, not both", &[&words::say(old), &words::say(name)])))
        }
        _ => {
            *slot = Some((name.to_string(), action));
            Ok(())
        }
    }
}

fn unknown(name: &str) -> String {
    let all = FLAGS.iter().chain(&WITH_VALUE);
    let near = all.map(|known| (distance(name, known), known)).min_by_key(|(d, _)| *d);
    match near {
        Some((d, known)) if d <= 3 => words::fill("there is no option {}; did you mean {}?", &[name, known]),
        _ => words::fill("there is no option {}; see --help", &[name]),
    }
}

/// How many letters to change to get from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut next = vec![i + 1];
        for ((cb, above_left), above) in b.iter().zip(&row).zip(row.iter().skip(1)) {
            let left = next.last().copied().unwrap_or(0);
            next.push((above_left + usize::from(ca != *cb)).min(above + 1).min(left + 1));
        }
        row = next;
    }
    row.last().copied().unwrap_or(0)
}

/// A script, a shared host, or a connection.
fn positional(first: &str, rest: &[String]) -> Result<Action> {
    let connect = |q: QuickConnect| Action::Connect(Box::new(q));
    if COMMANDS.contains(&first.to_lowercase().as_str()) {
        let all: Vec<String> = std::iter::once(first.to_string()).chain(rest.iter().cloned()).collect();
        return quick_connect_args(&all).map(connect);
    }
    let is_link = first.split_once("://").is_some_and(|(scheme, _)| scheme.len() > 1);
    // `user@host`, but not a path that happens to hold an '@'.
    let is_address =
        first.contains('@') && !first.contains(['/', '\\']) && !std::path::Path::new(first).exists();
    if is_link || is_address {
        return parse_quick_connect(first).map(connect);
    }
    if first.to_lowercase().ends_with(".shellglow") {
        return Ok(Action::Import(first.into()));
    }
    // Anything else must be a script file. Text that only looks like one is never run.
    if first.chars().any(|c| ";|&`$<>\"'\n\r".contains(c)) {
        return Err(invalid("that is neither a script file nor a place to connect to"));
    }
    Ok(Action::RunScript(first.into()))
}

/// Read what a person typed: `ssh user@host -p 2222`, `user@host:port`, `[v6]:port`, `telnet host port`,
/// `serial COM3 115200`, or a link such as `sftp://user@host`.
pub fn parse_quick_connect(text: &str) -> Result<QuickConnect> {
    quick_connect_args(&tokens(text).map_err(invalid)?)
}

/// The same for text already split into words.
pub fn quick_connect_args(words: &[String]) -> Result<QuickConnect> {
    let (first, rest) = words.split_first().ok_or_else(|| invalid("type where to connect to"))?;
    let mut q = QuickConnect { host: Host { id: new_id(), ..Host::default() }, ..QuickConnect::default() };
    if let Some((scheme, after)) = first.split_once("://") {
        link(&mut q, &scheme.to_lowercase(), after).map_err(invalid)?;
        if !rest.is_empty() {
            return Err(invalid("nothing may follow a link"));
        }
    } else {
        let command = Some(first.to_lowercase()).filter(|c| COMMANDS.contains(&c.as_str()));
        let done = match command.as_deref() {
            Some("serial") => serial(&mut q, rest),
            Some("mosh") => mosh(&mut q, rest),
            Some(c @ ("ssh" | "sftp")) => {
                q.host.protocol = if c == "ssh" { Protocol::Ssh } else { Protocol::Sftp };
                secure_shell(&mut q, rest)
            }
            Some(c) => {
                q.host.protocol = match c {
                    "telnet" => Protocol::Telnet,
                    "rlogin" => Protocol::Rlogin,
                    "vnc" => Protocol::Vnc,
                    "rdp" => Protocol::Rdp,
                    _ => Protocol::Ftp,
                };
                if c == "ftps" {
                    q.host.extra.insert("security".to_string(), "explicit".to_string());
                }
                plain(&mut q, rest)
            }
            None if first.starts_with('-') => Err("start with the host, or with ssh".to_string()),
            None => secure_shell_or_port(&mut q, words),
        };
        done.map_err(invalid)?;
    }
    q.finish();
    Ok(q)
}

impl QuickConnect {
    fn finish(&mut self) {
        if self.host.label.is_empty() {
            self.host.label = default_label(&self.host);
        }
        for f in &mut self.forwards {
            f.host.clone_from(&self.host.id);
        }
        if !self.hops.is_empty() {
            self.host.options.jump = Some(self.hops.iter().map(|h| h.id.clone()).collect());
        }
    }

    /// `user@host:port`, dropping a password.
    fn place(&mut self, text: &str) -> std::result::Result<(), String> {
        let (user, rest) = split_user(text);
        let (address, port) = split_host_port(rest)?;
        check_host(&address)?;
        self.host.address = address;
        if port.is_some() {
            set_port(&mut self.host, port);
        }
        if let Some(user) = user {
            let (name, password) = user.split_once(':').unwrap_or((user, ""));
            if !password.is_empty() {
                let text = "The password in the address was left out. You will be asked for it.";
                self.warnings.push(text.to_string());
            }
            self.user(name)?;
        }
        Ok(())
    }

    fn user(&mut self, name: &str) -> std::result::Result<(), String> {
        check_user(name)?;
        self.host.options.username = Some(name.to_string()).filter(|n| !n.is_empty());
        Ok(())
    }

    fn key(&mut self, path: &str) {
        let key = key_for(Some(path), None);
        self.host.options.key = Some(key.id.clone());
        self.keys.push(key);
    }

    fn left_out(&mut self, what: &str) {
        self.warnings.push(format!("{what} has no match here and was left out."));
    }
}

type Done = std::result::Result<(), String>;

/// `host`, `user@host:port` or `host port`.
fn secure_shell_or_port(q: &mut QuickConnect, words: &[String]) -> Done {
    if let [host, port] = words
        && port.chars().all(|c| c.is_ascii_digit())
    {
        q.place(host)?;
        set_port(&mut q.host, Some(parse_port(port)?));
        return Ok(());
    }
    secure_shell(q, words)
}

/// The options of `ssh` (and, with `-P`, of `sftp`).
fn secure_shell(q: &mut QuickConnect, words: &[String]) -> Done {
    let sftp = q.host.protocol == Protocol::Sftp;
    let mut words = words.iter();
    let mut placed = false;
    let mut command: Vec<&str> = Vec::new();
    let mut user: Option<String> = None;
    let mut port: Option<u16> = None;
    while let Some(word) = words.next() {
        let letters = word.strip_prefix('-').filter(|l| !l.is_empty());
        let Some(letters) = letters else {
            if placed {
                command.push(word);
                command.extend(words.by_ref().map(String::as_str));
            } else {
                q.place(word)?;
                placed = true;
            }
            continue;
        };
        if letters == "-" {
            // Everything after `--` is the host, then the command.
            if !placed && let Some(host) = words.next() {
                q.place(host)?;
                placed = true;
            }
            command.extend(words.by_ref().map(String::as_str));
            continue;
        }
        let mut letters = letters.chars();
        while let Some(letter) = letters.next() {
            let takes_value = if sftp { "BbcDFiJloPRSsX" } else { "BbcDEeFIiJLlmOopPQRSWw" };
            if !takes_value.contains(letter) {
                match letter {
                    'C' => q.host.options.compression = Some(true),
                    'A' if !sftp => q.host.options.agent_forwarding = Some(true),
                    'a' if !sftp => q.host.options.agent_forwarding = Some(false),
                    'X' | 'Y' if !sftp => q.host.options.x11_forwarding = Some(true),
                    'x' if !sftp => q.host.options.x11_forwarding = Some(false),
                    '4' | '6' | 'f' | 'G' | 'g' | 'K' | 'k' | 'M' | 'N' | 'n' | 'q' | 's' | 'T' | 't'
                    | 'V' | 'v' | 'y' | 'a' | 'A' | 'p' | 'r' => {}
                    other => return Err(words::fill("ssh has no option -{}", &[&other.to_string()])),
                }
                continue;
            }
            let attached: String = letters.by_ref().collect();
            let value = match attached.strip_prefix('=').unwrap_or(&attached) {
                "" => words.next().map(String::as_str).unwrap_or_default(),
                value => value,
            };
            if value.is_empty() {
                return Err(words::fill("-{} needs a value", &[&letter.to_string()]));
            }
            match (letter, sftp) {
                ('p', false) | ('P', true) => port = Some(parse_port(value)?),
                ('l', false) => user = Some(value.to_string()),
                ('i', _) => q.key(value),
                ('J', _) => q.hops = parse_hops(value)?,
                ('L', _) => q.forwards.push(parse_forward(ForwardKind::Local, value)?),
                ('R', false) => q.forwards.push(parse_forward(ForwardKind::Remote, value)?),
                ('D', false) => q.forwards.push(parse_forward(ForwardKind::Dynamic, value)?),
                ('o', _) => ssh_option(q, value, &mut port, &mut user)?,
                _ => q.left_out(&format!("-{letter}")),
            }
        }
    }
    if !placed {
        return Err("the host is missing".to_string());
    }
    if port.is_some() {
        set_port(&mut q.host, port);
    }
    if let Some(user) = user {
        q.user(&user)?;
    }
    if !command.is_empty() {
        let command = command.join(" ");
        if sftp {
            q.host.options.remote_folder = Some(command)
        } else {
            q.host.options.command = Some(command)
        }
    }
    Ok(())
}

/// `-o Name=value`.
fn ssh_option(q: &mut QuickConnect, text: &str, port: &mut Option<u16>, user: &mut Option<String>) -> Done {
    let (name, value) = text.split_once('=').or_else(|| text.split_once(' ')).ok_or("-o needs Name=value")?;
    let (name, value) = (name.trim(), value.trim());
    let yes = Some(!value.eq_ignore_ascii_case("no"));
    match name.to_lowercase().as_str() {
        "port" => *port = Some(parse_port(value)?),
        "user" => *user = Some(value.to_string()),
        "identityfile" => q.key(value),
        "proxyjump" => q.hops = parse_hops(value)?,
        "proxycommand" => {
            q.host.options.proxy = Some(Proxy::Command { command: to_proxy_command(value) });
        }
        "forwardagent" => q.host.options.agent_forwarding = yes,
        "forwardx11" => q.host.options.x11_forwarding = yes,
        // Either answer is kept: a yes must win over a setting that asks for untrusted.
        "forwardx11trusted" => {
            q.host.options.x11_untrusted =
                Some(matches!(value.to_ascii_lowercase().as_str(), "no" | "false"));
        }
        "compression" => q.host.options.compression = yes,
        "serveraliveinterval" => {
            let seconds = value.parse().map_err(|_| "ServerAliveInterval must be a number".to_string())?;
            q.host.options.keepalive_secs = Some(seconds);
        }
        _ => q.left_out(&format!("-o {name}")),
    }
    Ok(())
}

/// `[-l user] host [port]` for the simpler protocols.
fn plain(q: &mut QuickConnect, words: &[String]) -> Done {
    let mut places: Vec<&str> = Vec::new();
    let mut user: Option<&String> = None;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "-l" => user = Some(words.next().ok_or("-l needs a user name")?),
            w if w.starts_with('-') => {
                return Err(words::fill("{} does not take options here", &[q.host.protocol.id()]));
            }
            w => places.push(w),
        }
    }
    match places.as_slice() {
        [] => return Err("the host is missing".to_string()),
        [host] => q.place(host)?,
        [host, port] => {
            q.place(host)?;
            set_port(&mut q.host, Some(parse_port(port)?));
        }
        _ => return Err("expected a host and a port".to_string()),
    }
    // `host:1` is the usual way to write a VNC display.
    if q.host.protocol == Protocol::Vnc
        && let Some(display) = q.host.options.port.filter(|p| *p < 100)
    {
        set_port(&mut q.host, Some(5900 + display));
    }
    match user {
        Some(user) => q.user(user),
        None => Ok(()),
    }
}

/// `mosh [--ssh="ssh -p 2222"] [-p port] user@host [-- command]`.
fn mosh(q: &mut QuickConnect, words: &[String]) -> Done {
    q.host.protocol = Protocol::Mosh;
    let mut placed = false;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let (name, inline) = word.split_once('=').unwrap_or((word, ""));
        match name {
            "--" => {
                let command: Vec<&str> = words.by_ref().map(String::as_str).collect();
                q.host.options.command = Some(command.join(" ")).filter(|c| !c.is_empty());
            }
            "--ssh" => {
                let inner = tokens(inline)?;
                let mut inner = inner.iter().skip(1);
                while let Some(w) = inner.next() {
                    let value = inner.next().ok_or("--ssh: an option needs a value")?;
                    match w.as_str() {
                        "-p" => set_port(&mut q.host, Some(parse_port(value)?)),
                        "-i" => q.key(value),
                        "-J" => q.hops = parse_hops(value)?,
                        _ => q.left_out("an option in --ssh"),
                    }
                }
            }
            "-p" | "--port" => {
                let port = if inline.is_empty() { words.next().map(String::as_str) } else { Some(inline) };
                let port = port.ok_or("-p needs a port")?;
                // A range such as 60000:60010 is fine too.
                for part in port.split(':') {
                    parse_port(part)?;
                }
                q.host.extra.insert("mosh_port".to_string(), port.to_string());
            }
            n if n.starts_with('-') => q.left_out(n),
            _ if placed => return Err("write -- before the command".to_string()),
            _ => {
                q.place(word)?;
                placed = true;
            }
        }
    }
    if placed { Ok(()) } else { Err("the host is missing".to_string()) }
}

/// `serial COM3 115200 8N1`.
fn serial(q: &mut QuickConnect, words: &[String]) -> Done {
    q.host.protocol = Protocol::Serial;
    let (port, rest) = words.split_first().ok_or("the serial port is missing")?;
    let plain = !port.starts_with('-') && port.chars().all(|c| c.is_alphanumeric() || "/._-:\\".contains(c));
    if !plain {
        return Err("the serial port's name is not valid".to_string());
    }
    let mut settings = Serial {
        port: port.clone(),
        baud: 9600,
        data_bits: 8,
        parity: "none".to_string(),
        stop_bits: 1,
        flow: "none".to_string(),
    };
    let (speed, frame) = match rest {
        [] => (None, None),
        [speed] => (Some(speed), None),
        [speed, frame] => (Some(speed), Some(frame)),
        _ => return Err("expected a port, a speed and settings such as 8N1".to_string()),
    };
    if let Some(speed) = speed {
        let speed = speed.parse::<u32>().ok().filter(|s| *s > 0);
        settings.baud = speed.ok_or("the speed must be a number, such as 115200")?;
    }
    if let Some(frame) = frame {
        let letters: Vec<char> = frame.to_uppercase().chars().collect();
        let (bits, parity, stop) = match letters.as_slice() {
            [b @ '5'..='8', p @ ('N' | 'O' | 'E'), s @ '1'..='2'] => (*b, *p, *s),
            _ => return Err("the settings must look like 8N1".to_string()),
        };
        let digit = |c: char| c.to_digit(10).and_then(|d| u8::try_from(d).ok()).unwrap_or(1);
        settings.data_bits = digit(bits);
        settings.stop_bits = digit(stop);
        settings.parity = match parity {
            'O' => "odd",
            'E' => "even",
            _ => "none",
        }
        .to_string();
    }
    q.host.label.clone_from(port);
    q.host.serial = Some(settings);
    Ok(())
}

/// The part of a link after `scheme://`.
fn link(q: &mut QuickConnect, scheme: &str, after: &str) -> Done {
    q.host.protocol = match scheme {
        "http" | "https" => {
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            let (authority, path) = after.split_at_checked(end).unwrap_or((after, ""));
            let (user, rest) = split_user(authority);
            check_host(&split_host_port(rest)?.0)?;
            if user.is_some() {
                q.warnings.push("The sign-in in the address was left out.".to_string());
            }
            q.host.protocol = Protocol::Browser;
            q.host.address = format!("{scheme}://{rest}{path}");
            q.host.label = rest.to_string();
            return Ok(());
        }
        "serial" => {
            let words: Vec<String> = after.trim_end_matches('/').split('?').map(percent_decode).collect();
            return serial(q, &words);
        }
        "ftps" => Protocol::Ftp,
        "ssh" | "sftp" | "ftp" | "telnet" | "rlogin" | "mosh" | "vnc" | "rdp" | "xdmcp" => {
            Protocol::from_id(scheme).unwrap_or_default()
        }
        _ => return Err("links of this kind are not supported".to_string()),
    };
    if scheme == "ftps" {
        q.host.extra.insert("security".to_string(), "implicit".to_string());
    }
    // Some programs write rdp://full%20address=s:host:port&...
    let decoded;
    let after = match after.to_lowercase().starts_with("full%20address=s:") {
        true => {
            decoded = percent_decode(after.split('&').next().unwrap_or(after));
            decoded.split_once("=s:").map(|(_, h)| h).unwrap_or(&decoded)
        }
        false => after,
    };
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let (authority, path) = after.split_at_checked(end).unwrap_or((after, ""));
    let (user, rest) = split_user(authority);
    q.place(&percent_decode(rest))?;
    if let Some(user) = user {
        // "user;fingerprint=..." is part of the old ssh:// draft.
        let (name, password) = user.split_once(':').unwrap_or((user, ""));
        let name = name.split(';').next().unwrap_or(name);
        if !password.is_empty() {
            q.warnings.push("The password in the link was left out. You will be asked for it.".to_string());
        }
        q.user(&percent_decode(name))?;
    }
    let folder = percent_decode(path.split(['?', '#']).next().unwrap_or_default());
    let takes_folder = matches!(q.host.protocol, Protocol::Ssh | Protocol::Sftp | Protocol::Ftp);
    if takes_folder && folder.len() > 1 && !folder.chars().any(char::is_control) {
        q.host.options.remote_folder = Some(folder);
    }
    Ok(())
}

/// A link to a host, with no secrets in it. `None` for hosts that only make sense on this computer.
pub fn share_link(host: &Host) -> Option<String> {
    let scheme = match host.protocol {
        Protocol::Browser => {
            let shareable = host.address.starts_with("http://") || host.address.starts_with("https://");
            let has_sign_in = host.address.split('/').nth(2).is_some_and(|a| a.contains('@'));
            return (shareable && !has_sign_in).then(|| host.address.clone());
        }
        Protocol::Ftp if host.extra.get("security").is_some_and(|v| v == "implicit") => "ftps",
        Protocol::Serial
        | Protocol::Shell
        | Protocol::Wsl
        | Protocol::File
        | Protocol::S3
        | Protocol::WebDav
        | Protocol::AzureBlob
        | Protocol::Gcs => {
            return None;
        }
        other => other.id(),
    };
    if check_host(&host.address).is_err() {
        return None;
    }
    let user =
        host.options.username.as_ref().map(|u| format!("{}@", percent_encode(u, ""))).unwrap_or_default();
    let port = host.options.port.filter(|p| *p != host.protocol.default_port());
    let port = port.map(|p| format!(":{p}")).unwrap_or_default();
    let takes_folder = matches!(host.protocol, Protocol::Sftp | Protocol::Ftp);
    let folder = host.options.remote_folder.as_ref().filter(|f| takes_folder && f.starts_with('/'));
    let folder = folder.map(|f| percent_encode(f, "/")).unwrap_or_default();
    Some(format!("{scheme}://{user}{}{port}{folder}", bracket(&host.address)))
}

fn percent_encode(text: &str, keep: &str) -> String {
    text.bytes()
        .map(|b| match char::from(b) {
            c if b.is_ascii_alphanumeric() || "-._~".contains(c) || (b.is_ascii() && keep.contains(c)) => {
                c.to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
