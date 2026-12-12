// SPDX-License-Identifier: GPL-3.0-only
//! The effective configuration for one host, as `ssh -G` would work it out, with where every value came
//! from. `Match exec` and other conditions that need a program or the network are never evaluated: their
//! blocks stay inactive and are listed in [`Effective::unevaluated`].

use super::Context;
use super::directives::{self, Directive, Multiplicity, Support, Tokens};
use super::expand::{self, TokenValues};
use super::load::{BlockId, BlockKind, Code, Config, Criterion, Diagnostic, Entry, Item, Location, Severity};
use super::pattern;
use super::policy::Restriction;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// What is asked for: the name typed after `ssh`, and what a command line would say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub host: String,
    /// `-l user`: comes before anything in the files.
    pub user: Option<String>,
    /// `-p port`: comes before anything in the files.
    pub port: Option<u16>,
    /// For `Match sessiontype`: `shell`, `exec`, `subsystem` or `none`.
    pub session_type: Option<String>,
    /// For `Match command`.
    pub command: Option<String>,
    /// `-P tag`, for `Match tagged`.
    pub tag: Option<String>,
}

impl Request {
    pub fn host(name: &str) -> Self {
        Self { host: name.to_string(), ..Self::default() }
    }
}

/// How the Shellglow `# shellglow:ignore` mark is treated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// As OpenSSH reads the file: the mark is only a comment.
    #[default]
    OpenSsh,
    /// For importing: a marked block applies only to names it spells out.
    Import,
}

/// Which pass of the files a value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    First,
    /// The second reading `Match final` or `CanonicalizeHostname` asks for.
    Final,
}

/// A block, for showing where a value came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockRef {
    pub id: BlockId,
    /// `Host`, `Match`, or empty for the settings before a file's first block.
    pub kind: &'static str,
    /// Its line's arguments as written.
    pub header: String,
    pub file: PathBuf,
    pub line: usize,
}

/// A place in the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub file: PathBuf,
    pub line: usize,
    pub block: BlockRef,
    /// From a block that does not name this host itself: one with wildcards, a `Match`, or before any block.
    pub inherited: bool,
    pub pass: Pass,
}

/// Where a value came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Config(Place),
    /// The request (a command line's `-l` or `-p`).
    Request,
    /// OpenSSH's default, since nothing set it.
    Default,
}

impl Origin {
    pub fn place(&self) -> Option<&Place> {
        match self {
            Origin::Config(p) => Some(p),
            _ => None,
        }
    }
    pub fn is_default(&self) -> bool {
        matches!(self, Origin::Default)
    }
}

/// One line's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub args: Vec<String>,
    /// As written.
    pub raw: String,
    /// The arguments after `~`, `${NAME}` and `%` expansion, where the directive has them.
    pub expanded: Vec<String>,
    /// Why expansion stopped, if it did.
    pub unexpanded: Option<String>,
    pub origin: Origin,
}

impl Value {
    fn new(args: Vec<String>, raw: String, origin: Origin) -> Self {
        Self { expanded: args.clone(), args, raw, unexpanded: None, origin }
    }
    /// The first argument, expanded.
    pub fn first(&self) -> &str {
        self.expanded.first().map_or("", String::as_str)
    }
    fn at(&self) -> Option<(PathBuf, usize)> {
        self.origin.place().map(|p| (p.file.clone(), p.line))
    }
}

/// One directive's resolved value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// The lower-case key.
    pub key: String,
    /// The name as the manual writes it, or as written for one Shellglow does not know.
    pub name: String,
    /// What applies: one value, or one per line for directives that add up.
    pub values: Vec<Value>,
    /// Lines that applied to the host too but lost to an earlier one.
    pub overridden: Vec<Value>,
    pub directive: Option<&'static Directive>,
    /// What enterprise policy does to it (set by [`Effective::apply_policy`]).
    pub restriction: Option<Restriction>,
    /// Runs a local program, so a person must confirm it before it is used.
    pub needs_confirmation: bool,
}

impl Setting {
    pub fn support(&self) -> Support {
        self.directive.map_or(Support::Unknown, |d| d.support)
    }
    pub fn is_executable(&self) -> bool {
        self.directive.is_some_and(|d| d.executable)
    }
    /// Whether every value comes from a block that does not name this host itself.
    pub fn is_inherited(&self) -> bool {
        self.values.iter().all(|v| v.origin.place().is_none_or(|p| p.inherited))
    }
    /// Whether a later line tried to set it too.
    pub fn is_overridden(&self) -> bool {
        !self.overridden.is_empty()
    }
    /// Whether the value is OpenSSH's default rather than anything written.
    pub fn is_default(&self) -> bool {
        self.values.iter().all(|v| v.origin.is_default())
    }
    /// The first argument of the first value, expanded.
    pub fn first(&self) -> &str {
        self.values.first().map_or("", Value::first)
    }
}

/// A `Match` whose conditions could not be decided safely: its settings were not applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unevaluated {
    pub block: BlockRef,
    pub reason: String,
}

/// A value that lost to another with a different value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub key: String,
    pub winner: Value,
    pub loser: Value,
}

/// Something about a setting that Shellglow will not do as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unresolved {
    pub key: String,
    pub name: String,
    pub support: Support,
    pub why: String,
}

/// The effective configuration for one host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effective {
    /// The name asked for.
    pub host: String,
    /// In the order they were first set; `HostName`, `Port` and `User` are always there, with
    /// [`Origin::Default`] when nothing set them.
    pub settings: Vec<Setting>,
    pub unevaluated: Vec<Unevaluated>,
    pub diagnostics: Vec<Diagnostic>,
    pub final_pass: bool,
    /// Blocks that applied, in either pass.
    pub active: Vec<BlockId>,
}

/// Resolve one host.
pub fn resolve(config: &Config, request: &Request, cx: &Context, mode: Mode) -> Effective {
    let mut r = Resolver {
        config,
        request,
        cx,
        mode,
        out: Effective { host: request.host.clone(), ..Effective::default() },
        index: HashMap::new(),
        done: HashSet::new(),
        undecided: HashSet::new(),
        full: HashSet::new(),
    };
    if let Some(user) = &request.user {
        r.set_from_request("user", user);
    }
    if let Some(port) = request.port {
        r.set_from_request("port", &port.to_string());
    }
    let mut seen = vec![false; config.blocks.len()];
    r.pass(&request.host, Pass::First, &mut seen);
    let canonicalize = r.first("canonicalizehostname").is_some_and(|v| !matches!(v.as_str(), "no" | "none"));
    let wants_final = canonicalize
        || config.blocks.iter().any(|b| match &b.kind {
            BlockKind::Match(Ok(conditions)) => {
                // `canonical` only holds in a second pass something else asked for.
                conditions.iter().any(|c| c.criterion == Criterion::Final)
            }
            _ => false,
        });
    if wants_final {
        r.out.final_pass = true;
        let host = r.current_host(&request.host);
        r.pass(&host, Pass::Final, &mut seen);
        if canonicalize {
            let msg = "CanonicalizeHostname: the name was not canonicalised, since that needs DNS; it was read again as written".to_string();
            r.out.diagnostics.push(Diagnostic {
                severity: Severity::Info,
                code: Code::Unevaluated,
                file: None,
                line: None,
                message: msg,
            });
        }
    }
    r.out.active = seen.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i).collect();
    r.defaults();
    r.expand();
    r.out
}

struct Resolver<'a> {
    config: &'a Config,
    request: &'a Request,
    cx: &'a Context,
    mode: Mode,
    out: Effective,
    index: HashMap<String, usize>,
    /// Lines already applied.
    done: HashSet<Location>,
    /// Blocks already reported as undecided.
    undecided: HashSet<BlockId>,
    /// Directives already reported as holding too many lines.
    full: HashSet<String>,
}

impl Resolver<'_> {
    fn first(&self, key: &str) -> Option<String> {
        let s = self.out.settings.get(*self.index.get(key)?)?;
        s.values.first().and_then(|v| v.args.first()).map(|a| a.to_lowercase())
    }

    fn first_raw(&self, key: &str) -> Option<&str> {
        let s = self.out.settings.get(*self.index.get(key)?)?;
        s.values.first().and_then(|v| v.args.first()).map(String::as_str)
    }

    fn set_from_request(&mut self, key: &str, value: &str) {
        let setting = Setting {
            key: key.to_string(),
            name: directives::lookup(key).map_or(key, |d| d.name).to_string(),
            values: vec![Value::new(vec![value.to_string()], value.to_string(), Origin::Request)],
            overridden: Vec::new(),
            directive: directives::lookup(key),
            restriction: None,
            needs_confirmation: false,
        };
        self.index.insert(key.to_string(), self.out.settings.len());
        self.out.settings.push(setting);
    }

    /// The host name `Match host` compares: `HostName` so far with `%h` filled in, else the name given.
    /// `%h` is always the name asked for: in the final pass, the name given already went through `HostName`.
    fn current_host(&self, host: &str) -> String {
        match self.first_raw("hostname") {
            Some(name) => expand::percent(
                name,
                Tokens::Host,
                &TokenValues { host: Some(self.request.host.clone()), ..TokenValues::default() },
            )
            .unwrap_or_else(|_| name.to_string()),
            None => host.to_string(),
        }
    }

    fn block_ref(&self, id: BlockId) -> BlockRef {
        let block = self.config.blocks.get(id);
        let kind = match block.map(|b| &b.kind) {
            Some(BlockKind::Host(_)) => "Host",
            Some(BlockKind::Match(_)) => "Match",
            _ => "",
        };
        let at = block.map_or(Location { file: 0, line: 0 }, |b| b.at);
        BlockRef {
            id,
            kind,
            header: block.map(|b| b.header.clone()).unwrap_or_default(),
            file: self.config.path(at.file).map(PathBuf::from).unwrap_or_default(),
            line: at.line,
        }
    }

    fn pass(&mut self, host: &str, pass: Pass, seen: &mut [bool]) {
        let mut active: Vec<Option<bool>> = vec![None; self.config.blocks.len()];
        let mut inherited: Vec<bool> = vec![true; self.config.blocks.len()];
        for item in &self.config.items {
            match item {
                Item::Enter(id) => {
                    let Some(block) = self.config.blocks.get(*id) else { continue };
                    let parent = block.parent.is_none_or(|p| active.get(p).copied().flatten() == Some(true));
                    let (on, named) = if parent { self.decide(*id, host, pass) } else { (false, false) };
                    if let Some(slot) = active.get_mut(*id) {
                        *slot = Some(on);
                    }
                    if let Some(slot) = inherited.get_mut(*id) {
                        *slot = !named;
                    }
                    if on && let Some(s) = seen.get_mut(*id) {
                        *s = true;
                    }
                }
                Item::Resume(_) => {}
                Item::Entry(entry) => {
                    if active.get(entry.block).copied().flatten() == Some(true) {
                        let from_named = !inherited.get(entry.block).copied().unwrap_or(true);
                        self.apply(entry, pass, !from_named);
                    }
                }
            }
        }
    }

    /// Whether a block applies, and whether it names this host itself.
    fn decide(&mut self, id: BlockId, host: &str, pass: Pass) -> (bool, bool) {
        let Some(block) = self.config.blocks.get(id) else { return (false, false) };
        match &block.kind {
            BlockKind::Top => (!(block.ignored && self.mode == Mode::Import), false),
            BlockKind::Host(patterns) => {
                let named = patterns.iter().any(|p| p == host);
                if block.ignored && self.mode == Mode::Import {
                    return (patterns.iter().any(|p| p.eq_ignore_ascii_case(host)), named);
                }
                (pattern::host_line(patterns, host), named)
            }
            BlockKind::Match(Err(_)) => (false, false),
            BlockKind::Match(Ok(conditions)) => {
                if block.ignored && self.mode == Mode::Import {
                    return (false, false);
                }
                let mut unknown: Option<String> = None;
                for condition in conditions {
                    let result = self.criterion(&condition.criterion, host, pass);
                    match result {
                        Ok(matched) if matched == condition.negated => return (false, false),
                        Ok(_) => {}
                        Err(why) => {
                            unknown.get_or_insert(why);
                        }
                    }
                }
                match unknown {
                    Some(reason) => {
                        if self.undecided.insert(id) {
                            let block = self.block_ref(id);
                            self.out.unevaluated.push(Unevaluated { block, reason });
                        }
                        (false, false)
                    }
                    None => (true, false),
                }
            }
        }
    }

    fn criterion(&self, c: &Criterion, host: &str, pass: Pass) -> Result<bool, String> {
        let user = || -> Result<String, String> {
            self.first_raw("user")
                .map(str::to_string)
                .or_else(|| self.cx.local_user.clone())
                .ok_or_else(|| "the user is not known".to_string())
        };
        match c {
            Criterion::All => Ok(true),
            Criterion::Canonical | Criterion::Final => Ok(pass == Pass::Final),
            Criterion::Exec(_) => {
                Err("Match exec runs a program, which Shellglow never does to read a configuration".into())
            }
            Criterion::LocalNetwork(_) => {
                Err("Match localnetwork depends on this computer's networks when connecting".into())
            }
            Criterion::Version(_) => Err("Match version compares the OpenSSH version".into()),
            Criterion::Host(list) => Ok(pattern::list(&self.current_host(host), list, true)),
            Criterion::OriginalHost(list) => Ok(pattern::list(&self.request.host, list, true)),
            Criterion::User(list) => Ok(pattern::list(&user()?, list, false)),
            Criterion::LocalUser(list) => {
                let local = self.cx.local_user.as_deref().ok_or("the local user is not known")?;
                Ok(pattern::list(local, list, false))
            }
            Criterion::Tagged(list) => {
                let tag = self.request.tag.clone().or_else(|| self.first_raw("tag").map(str::to_string));
                Ok(pattern::list(tag.as_deref().unwrap_or_default(), list, false))
            }
            Criterion::SessionType(list) => {
                let kind =
                    self.request.session_type.as_deref().ok_or("the kind of session is not known yet")?;
                Ok(pattern::list(kind, list, false))
            }
            Criterion::Command(list) => {
                let command = self.request.command.as_deref().ok_or("the command is not known yet")?;
                Ok(pattern::list(command, list, false))
            }
        }
    }

    fn apply(&mut self, entry: &Entry, pass: Pass, inherited: bool) {
        // The second pass reads the same lines again: one line counts once, even if its value is gone since.
        if !self.done.insert(entry.at) {
            return;
        }
        let place = Place {
            file: self.config.path(entry.at.file).map(PathBuf::from).unwrap_or_default(),
            line: entry.at.line,
            block: self.block_ref(entry.block),
            inherited,
            pass,
        };
        let value = Value::new(entry.args.clone(), entry.raw.clone(), Origin::Config(place));
        let key = entry.key.as_str();
        let directive = directives::lookup(key);
        if key == "port" && entry.args.first().is_none_or(|p| !p.parse::<u16>().is_ok_and(|p| p > 0)) {
            let at = Some(entry.at.line);
            self.out.diagnostics.push(Diagnostic {
                severity: Severity::Error,
                code: Code::BadValue,
                file: value.at().map(|(f, _)| f),
                line: at,
                message: format!("Port {} is not a port number", super::clean(&entry.raw)),
            });
        }
        // ProxyJump and ProxyCommand rule each other out: whichever comes first.
        let rival = match key {
            "proxyjump" => Some("proxycommand"),
            "proxycommand" => Some("proxyjump"),
            _ => None,
        };
        let multiplicity = directive.map_or(Multiplicity::First, |d| d.multiplicity);
        let at = value.at();
        let mut dropped = false;
        match self.index.get(key).copied() {
            Some(i) => {
                let Some(s) = self.out.settings.get_mut(i) else { return };
                match multiplicity {
                    Multiplicity::First => s.overridden.push(value),
                    Multiplicity::Accumulate => dropped = !add(s, value),
                }
            }
            None => {
                let lost = rival.and_then(|r| self.index.get(r).copied());
                let mut s = Setting {
                    key: key.to_string(),
                    name: directive.map_or_else(|| entry.name.clone(), |d| d.name.to_string()),
                    values: Vec::new(),
                    overridden: Vec::new(),
                    directive,
                    restriction: None,
                    needs_confirmation: false,
                };
                if lost.is_some() {
                    s.overridden.push(value);
                } else if multiplicity == Multiplicity::Accumulate {
                    dropped = !add(&mut s, value);
                } else {
                    s.values.push(value);
                }
                self.index.insert(key.to_string(), self.out.settings.len());
                self.out.settings.push(s);
            }
        }
        if dropped && self.full.insert(key.to_string()) {
            let (file, line) = at.map_or((None, None), |(f, l)| (Some(f), Some(l)));
            let name = directive.map_or(key, |d| d.name);
            self.out.diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: Code::TooManyEntries,
                file,
                line,
                message: format!("only the first {MOST_LINES} {name} lines are used"),
            });
        }
    }

    fn defaults(&mut self) {
        let host = self.request.host.clone();
        let local = self.cx.local_user.clone();
        for (key, value) in [("hostname", Some(host)), ("port", Some("22".to_string())), ("user", local)] {
            let Some(value) = value else { continue };
            let has = self
                .index
                .get(key)
                .and_then(|i| self.out.settings.get(*i))
                .is_some_and(|s| !s.values.is_empty());
            if has {
                continue;
            }
            let v = Value::new(vec![value.clone()], value, Origin::Default);
            match self.index.get(key).and_then(|i| self.out.settings.get_mut(*i)) {
                Some(s) => s.values.push(v),
                None => {
                    self.index.insert(key.to_string(), self.out.settings.len());
                    self.out.settings.push(Setting {
                        key: key.to_string(),
                        name: directives::lookup(key).map_or(key, |d| d.name).to_string(),
                        values: vec![v],
                        overridden: Vec::new(),
                        directive: directives::lookup(key),
                        restriction: None,
                        needs_confirmation: false,
                    });
                }
            }
        }
    }

    fn expand(&mut self) {
        let original = self.request.host.clone();
        let hostname = self.current_host(&original);
        let first = |key: &str| self.first_raw(key).map(str::to_string);
        let values = TokenValues {
            host: Some(hostname.clone()),
            original: Some(original.clone()),
            port: first("port"),
            remote_user: first("user"),
            local_user: self.cx.local_user.clone(),
            home: self.cx.home.as_ref().map(|h| h.to_string_lossy().into_owned()),
            uid: self.cx.uid.map(|u| u.to_string()),
            local_short: self.cx.local_host.as_ref().map(|h| h.split('.').next().unwrap_or(h).to_string()),
            local_host: self.cx.local_host.clone(),
            key_alias: first("hostkeyalias").or(Some(original)),
            jump: Some(first("proxyjump").filter(|j| !j.eq_ignore_ascii_case("none")).unwrap_or_default()),
        };
        let home = self.cx.home.clone();
        let local_user = self.cx.local_user.clone();
        // In `HostName`, `%h` is the name as asked for, not the one it becomes.
        let for_hostname = TokenValues { host: Some(self.request.host.clone()), ..values.clone() };
        let mut problems = Vec::new();
        // How much longer than written all values together may still get.
        let mut left = MOST_GROWTH;
        for s in &mut self.out.settings {
            let Some(d) = s.directive else { continue };
            let values = if s.key == "hostname" { &for_hostname } else { &values };
            if d.tokens == Tokens::None && !d.env && !d.tilde {
                continue;
            }
            for v in s.values.iter_mut().filter(|v| !v.origin.is_default() && v.origin != Origin::Request) {
                let mut out = Vec::new();
                for arg in &v.args {
                    // `none` means none, in every directive that takes it.
                    if arg.eq_ignore_ascii_case("none") {
                        out.push(arg.clone());
                        continue;
                    }
                    let step = (|| {
                        if left == 0 {
                            return Err(expand::Unexpanded::TooLong);
                        }
                        let mut text = arg.clone();
                        if d.tilde {
                            text = expand::tilde(&text, home.as_deref(), local_user.as_deref())?;
                        }
                        if d.env {
                            text = expand::variables(&text, &self.cx.env)?;
                        }
                        if d.tokens != Tokens::None {
                            text = expand::percent(&text, d.tokens, values)?;
                        }
                        // Never kept beyond the limit, and nothing more is tried after it.
                        match left.checked_sub(text.len().saturating_sub(arg.len())) {
                            Some(rest) => left = rest,
                            None => {
                                left = 0;
                                return Err(expand::Unexpanded::TooLong);
                            }
                        }
                        Ok::<String, expand::Unexpanded>(text)
                    })();
                    match step {
                        Ok(text) => out.push(text),
                        Err(why) => {
                            if why == expand::Unexpanded::TooLong {
                                // It took as much work as one that fits.
                                left = left.saturating_sub(expand::LONGEST);
                            }
                            // One line is reported once, for its first problem.
                            if v.unexpanded.is_none() {
                                v.unexpanded = Some(why.to_string());
                                problems.push((v.at(), format!("{}: {why}", d.name)));
                            }
                            out.push(arg.clone());
                        }
                    }
                }
                v.expanded = out;
            }
        }
        for (at, message) in problems {
            let (file, line) = at.map_or((None, None), |(f, l)| (Some(f), Some(l)));
            self.out.diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: Code::Expansion,
                file,
                line,
                message,
            });
        }
    }
}

/// The most lines of one directive that add up. More than any host needs; it also keeps looking for doubles
/// quick. What is beyond it is reported.
const MOST_LINES: usize = 1024;

/// How many bytes expansion may add to one host's values together: many short values that each name one long
/// one could otherwise fill the memory.
const MOST_GROWTH: usize = 1 << 20;

/// Add a line to a directive that adds up: the same value twice counts once, and `SendEnv -NAME` takes
/// earlier names away, word by word. `false` when there are too many lines already.
fn add(s: &mut Setting, mut value: Value) -> bool {
    if s.key == "sendenv" {
        let mut keep: Vec<String> = Vec::new();
        for word in &value.args {
            let Some(pattern) = word.strip_prefix('-') else {
                keep.push(word.clone());
                continue;
            };
            keep.retain(|a| !pattern::wildcard(pattern, a));
            for v in &mut s.values {
                v.args.retain(|a| !pattern::wildcard(pattern, a));
                v.expanded.retain(|a| !pattern::wildcard(pattern, a));
            }
        }
        s.values.retain(|v| !v.args.is_empty());
        if keep.is_empty() {
            return true;
        }
        value.expanded.clone_from(&keep);
        value.args = keep;
    }
    let double = s.values.iter().any(|v| v.args == value.args);
    if double || s.values.len() >= MOST_LINES {
        s.overridden.push(value);
        return double;
    }
    s.values.push(value);
    true
}

impl Effective {
    /// A setting by any of its names, in any case.
    pub fn get(&self, name: &str) -> Option<&Setting> {
        let key = directives::key_of(name);
        self.settings.iter().find(|s| s.key == key)
    }
    /// The first expanded argument of a setting.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|s| !s.values.is_empty()).map(Setting::first)
    }
    /// Every value of a setting that adds up, or the one of any other.
    pub fn values(&self, name: &str) -> Vec<&Value> {
        self.get(name).map(|s| s.values.iter().collect()).unwrap_or_default()
    }
    /// The address to connect to.
    pub fn hostname(&self) -> &str {
        self.value("hostname").unwrap_or(&self.host)
    }
    pub fn port(&self) -> u16 {
        self.value("port").and_then(|p| p.parse().ok()).unwrap_or(22)
    }
    pub fn user(&self) -> Option<&str> {
        self.value("user")
    }
    /// Where a setting's value came from.
    pub fn origin(&self, name: &str) -> Option<&Origin> {
        self.get(name).and_then(|s| s.values.first()).map(|v| &v.origin)
    }

    /// Values that lost to an earlier, different one.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut out = Vec::new();
        for s in &self.settings {
            let Some(winner) = s.values.first() else {
                // Lost entirely to its rival (ProxyJump against ProxyCommand).
                let rival = match s.key.as_str() {
                    "proxyjump" => self.get("proxycommand"),
                    "proxycommand" => self.get("proxyjump"),
                    _ => None,
                };
                if let Some(winner) = rival.and_then(|r| r.values.first()) {
                    out.extend(s.overridden.iter().map(|l| Conflict {
                        key: s.key.clone(),
                        winner: winner.clone(),
                        loser: l.clone(),
                    }));
                }
                continue;
            };
            if s.directive.is_some_and(|d| d.multiplicity == Multiplicity::Accumulate) {
                continue;
            }
            for loser in s.overridden.iter().filter(|l| l.args != winner.args) {
                out.push(Conflict { key: s.key.clone(), winner: winner.clone(), loser: loser.clone() });
            }
        }
        out
    }

    /// What Shellglow's own engine will not do as the files say: directives it only keeps, programs it will
    /// not run unasked, values policy changes, and expansions that failed.
    pub fn unresolved(&self) -> Vec<Unresolved> {
        let mut out = Vec::new();
        for s in self.settings.iter().filter(|s| !s.is_default() && !s.values.is_empty()) {
            let support = s.support();
            let mut why = Vec::new();
            match support {
                Support::Native => {}
                _ => why
                    .push(s.directive.map_or("Shellglow does not know this directive".to_string(), |d| {
                        d.note.to_string()
                    })),
            }
            if s.needs_confirmation {
                why.push("it runs a program on this computer, so it is used only once confirmed".into());
            }
            if let Some(r) = &s.restriction {
                why.push(r.message.clone());
            }
            why.extend(s.values.iter().filter_map(|v| v.unexpanded.clone()));
            if !why.is_empty() {
                out.push(Unresolved {
                    key: s.key.clone(),
                    name: s.name.clone(),
                    support,
                    why: why.join("; "),
                });
            }
        }
        out
    }

    /// The known hosts files OpenSSH would read for this host, expanded.
    pub fn known_hosts_files(&self, cx: &Context) -> Vec<String> {
        let home = cx.home.as_deref();
        let expand =
            |p: &str| expand::tilde(p, home, cx.local_user.as_deref()).unwrap_or_else(|_| p.to_string());
        let list = |key: &str, defaults: &[&str]| -> Vec<String> {
            match self.get(key).and_then(|s| s.values.first()) {
                Some(v) if v.args.iter().any(|a| a.eq_ignore_ascii_case("none")) => Vec::new(),
                Some(v) => v.expanded.iter().map(|p| expand(p)).collect(),
                None => defaults.iter().map(|p| expand(p)).collect(),
            }
        };
        let system = super::load::system_folder();
        let global: Vec<String> = ["ssh_known_hosts", "ssh_known_hosts2"]
            .iter()
            .map(|n| system.join(n).to_string_lossy().into_owned())
            .collect();
        let global: Vec<&str> = global.iter().map(String::as_str).collect();
        let mut out = list("userknownhostsfile", &["~/.ssh/known_hosts", "~/.ssh/known_hosts2"]);
        out.extend(list("globalknownhostsfile", &global));
        out
    }

    /// The name a server key is filed under in known hosts: `HostKeyAlias` as it is, else the host name, in
    /// `[name]:port` form for a port other than 22.
    pub fn known_hosts_name(&self) -> String {
        if let Some(alias) = self.value("hostkeyalias") {
            return alias.to_lowercase();
        }
        let name = self.hostname().to_lowercase();
        match self.port() {
            22 => name,
            port => format!("[{name}]:{port}"),
        }
    }

    /// `ssh -G`-style lines: the lower-case key and its expanded value, one line per value.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in &self.settings {
            for v in &s.values {
                out.push(format!("{} {}", s.key, v.expanded.join(" ")));
            }
        }
        out
    }
}
