// SPDX-License-Identifier: GPL-3.0-only
//! Reading configuration files into one ordered list of blocks and settings, following `Include` only inside
//! approved folders and within limits (ADR 0045). Nothing here runs a program or reaches the network.

use super::directives::{self, Support};
use super::lexer::{self, LexError};
use super::pattern;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// The Shellglow mark that keeps a block out of an import.
pub const IGNORE_MARK: &str = "shellglow:ignore";

/// A block's index in [`Config::blocks`].
pub type BlockId = usize;

/// Where something was written: a file's index in [`Config::files`] and a line, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Location {
    pub file: usize,
    pub line: usize,
}

/// One file that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    /// As it was reached (before symbolic links are followed).
    pub path: PathBuf,
    /// 0 for the file asked for, 1 for one it includes, and so on.
    pub depth: usize,
    /// The `Include` line that brought it in.
    pub included_from: Option<Location>,
    pub size: u64,
    /// SHA-256 of its bytes, to tell a real change from a touched file.
    pub digest: [u8; 32],
}

/// A `Match` condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Criterion {
    All,
    Canonical,
    Final,
    /// Runs a program: never evaluated by Shellglow.
    Exec(String),
    /// Depends on this computer's networks at connection time: never evaluated while reading.
    LocalNetwork(String),
    Host(String),
    OriginalHost(String),
    User(String),
    LocalUser(String),
    Tagged(String),
    /// The OpenSSH version: Shellglow is not OpenSSH, so it is never evaluated.
    Version(String),
    SessionType(String),
    Command(String),
}

/// A condition, possibly negated with `!`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    pub negated: bool,
    pub criterion: Criterion,
}

/// What opens a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    /// The start of a file, before its first `Host` or `Match`.
    Top,
    Host(Vec<String>),
    /// The conditions, or why they could not be read (then the block never applies, as OpenSSH would refuse
    /// the file).
    Match(Result<Vec<Condition>, String>),
}

/// A block of settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// The `Host` or `Match` line's arguments as written.
    pub header: String,
    /// Where the block starts; for [`BlockKind::Top`], the file's first line.
    pub at: Location,
    /// The block whose activity this one depends on: for a file's top, the block holding the `Include`
    /// that brought the file in; for a `Host` or `Match` block, its file's top.
    pub parent: Option<BlockId>,
    /// Marked `# shellglow:ignore`: its names are not imported as hosts.
    pub ignored: bool,
    /// Comment lines right above the block, without their `#`.
    pub comments: Vec<String>,
}

/// One setting line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The directive's key: its lower-case name, older names mapped to newer ones.
    pub key: String,
    /// The keyword as written.
    pub name: String,
    pub args: Vec<String>,
    /// The arguments as written.
    pub raw: String,
    pub at: Location,
    pub block: BlockId,
}

/// The configuration in reading order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A block starts here; its condition is decided at this point.
    Enter(BlockId),
    /// Back in a block after an included file ended: its earlier decision stands.
    Resume(BlockId),
    Entry(Entry),
}

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Info,
    /// Read, but something was left out or not followed.
    Warning,
    /// OpenSSH would refuse the file, or a file could not be read.
    Error,
}

/// What a diagnostic is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Code {
    Quotes,
    MissingArgument,
    UnknownDirective,
    DeprecatedDirective,
    BadMatch,
    BadValue,
    IncludeNotFollowed,
    IncludeMissing,
    IncludeOutside,
    IncludeCycle,
    IncludeDepth,
    TooManyFiles,
    TooLarge,
    Encoding,
    Unreadable,
    TooManyEntries,
    /// A `Match` that Shellglow could not decide without running something or reaching the network.
    Unevaluated,
    /// A token or variable that could not be expanded.
    Expansion,
    /// A directive that runs a local program, kept inactive.
    Executable,
}

/// Something a person should know about a configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Code,
    pub file: Option<PathBuf>,
    pub line: Option<usize>,
    pub message: String,
}

/// An `Include` line and what came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Include {
    pub at: Location,
    pub pattern: String,
    /// The files read for it, in order.
    pub files: Vec<PathBuf>,
}

/// Limits on what one configuration may make Shellglow read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Nested includes; OpenSSH's own limit is 16.
    pub depth: usize,
    pub files: usize,
    pub file_bytes: u64,
    pub total_bytes: u64,
    /// Setting lines in all files together.
    pub entries: usize,
    /// Names looked at in one folder while expanding a wildcard.
    pub folder_entries: usize,
    /// Names looked at for all wildcards together, and the most files one `Include` may name.
    pub names: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 16,
            files: 256,
            file_bytes: 4 << 20,
            total_bytes: 16 << 20,
            entries: 100_000,
            folder_entries: 4096,
            names: 65_536,
        }
    }
}

/// Where a configuration may lead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadOptions {
    /// Where a relative `Include` is anchored: `~/.ssh` for a person's own configuration, the system SSH
    /// folder for the system's. `None`: includes are reported and not followed.
    pub include_base: Option<PathBuf>,
    /// The folders included files may be in, after symbolic links are followed. Empty: none.
    pub roots: Vec<PathBuf>,
    /// The home folder, for `~`.
    pub home: Option<PathBuf>,
    pub limits: Limits,
}

impl LoadOptions {
    /// A person's own configuration: includes are followed inside `~/.ssh` and the system SSH folder.
    pub fn user(home: &Path) -> Self {
        let ssh = home.join(".ssh");
        Self {
            include_base: Some(ssh.clone()),
            roots: vec![ssh, system_folder()],
            home: Some(home.to_path_buf()),
            limits: Limits::default(),
        }
    }
    /// A file from elsewhere: nothing it includes is read.
    pub fn untrusted() -> Self {
        Self::default()
    }
}

/// The system's SSH folder: `%ProgramData%\ssh` on Windows, `/etc/ssh` elsewhere (`/run/host/etc/ssh` in a
/// Flatpak, where the computer's `/etc` is).
pub fn system_folder() -> PathBuf {
    #[cfg(windows)]
    {
        let data =
            std::env::var_os("ProgramData").map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
        data.join("ssh")
    }
    #[cfg(not(windows))]
    {
        shellglow_osbind::host::system_file(Path::new("/etc/ssh"))
    }
}

/// Why a configuration could not be read at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    Missing(PathBuf),
    Unreadable(PathBuf, String),
    TooLarge(PathBuf, u64),
    Encoding(PathBuf),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Missing(p) => write!(f, "{} does not exist", p.display()),
            LoadError::Unreadable(p, why) => write!(f, "{} could not be read: {why}", p.display()),
            LoadError::TooLarge(p, limit) => {
                write!(f, "{} is larger than {limit} bytes, too large to be a configuration", p.display())
            }
            LoadError::Encoding(p) => write!(f, "{} is not UTF-8 text", p.display()),
        }
    }
}

/// Something to look at again to see whether the configuration changed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Watched {
    File(PathBuf),
    /// A folder a wildcard was expanded in, or where an included file is missing.
    Folder(PathBuf),
}

/// What [`Watched`] things looked like: size and time for files, the names in folders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe(Vec<Look>);

impl Probe {
    /// One file, as it looks now.
    pub fn of(path: &Path) -> Self {
        Self(vec![look(&Watched::File(path.to_path_buf()))])
    }
    /// The same things, as they look now.
    pub fn again(&self) -> Self {
        Self(self.0.iter().map(|(w, ..)| look(w)).collect())
    }
}

/// One watched thing: its size, time and whether it can be opened if a file, its names if a folder.
type Look = (Watched, Option<(u64, Option<SystemTime>, bool)>, Vec<String>);

/// A configuration, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub files: Vec<SourceFile>,
    pub blocks: Vec<Block>,
    pub items: Vec<Item>,
    pub includes: Vec<Include>,
    pub diagnostics: Vec<Diagnostic>,
    /// What to look at to notice a change, and how it looked just before it was read: a change made while
    /// reading then shows as one afterwards.
    pub watched: BTreeMap<Watched, Look>,
    /// How many errors were found, also those beyond the most diagnostics kept.
    pub errors: usize,
}

/// A name declared on a `Host` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    pub block: BlockId,
    pub at: Location,
    pub ignored: bool,
}

impl Config {
    /// Text that is not a file on this computer: `Include` lines are reported, never followed.
    pub fn parse_text(text: &str, name: &str) -> Config {
        let mut reader = Reader::new(None);
        let bytes = text.as_bytes();
        let raw = Raw { size: u64::try_from(bytes.len()).unwrap_or(u64::MAX), digest: digest(bytes) };
        reader.file(Path::new(name), None, 0, None, text, raw);
        reader.config
    }

    /// Read a file and what it includes.
    pub fn load(path: &Path, options: &LoadOptions) -> Result<Config, LoadError> {
        let mut reader = Reader::new(Some(options));
        reader.watch(Watched::File(path.to_path_buf()));
        let (text, raw) = read(path, options.limits.file_bytes.min(options.limits.total_bytes))?;
        reader.total = raw.size;
        let canonical = std::fs::canonicalize(path).ok();
        if let Some(c) = &canonical {
            reader.stack.push(c.clone());
        }
        reader.file(path, None, 0, None, &text, raw);
        Ok(reader.config)
    }

    /// The path of a file by its index.
    pub fn path(&self, file: usize) -> Option<&Path> {
        self.files.get(file).map(|f| f.path.as_path())
    }

    /// Every name a `Host` line declares (no wildcards or negations), once, in order of first declaration.
    /// Case counts, as it does for OpenSSH.
    pub fn declared(&self) -> Vec<Declared> {
        let mut seen = BTreeSet::new();
        self.declarations().into_iter().filter(|d| seen.insert(d.name.clone())).collect()
    }

    /// Every declaration of every name, in order: the first may be in a block that does not apply, or be
    /// marked to be ignored.
    pub fn declarations(&self) -> Vec<Declared> {
        let mut out = Vec::new();
        for (id, block) in self.blocks.iter().enumerate() {
            let BlockKind::Host(patterns) = &block.kind else { continue };
            for name in patterns.iter().filter(|p| !pattern::is_pattern(p)) {
                out.push(Declared { name: name.clone(), block: id, at: block.at, ignored: block.ignored });
            }
        }
        out
    }

    /// Whether there is an error OpenSSH would refuse the configuration for.
    pub fn has_errors(&self) -> bool {
        self.errors > 0
    }

    /// How everything looked when this configuration was read.
    pub fn baseline(&self) -> Probe {
        Probe(self.watched.values().cloned().collect())
    }

    /// The current state of everything this configuration was read from.
    pub fn probe(&self) -> Probe {
        self.baseline().again()
    }
}

fn look(w: &Watched) -> Look {
    match w {
        Watched::File(p) => {
            // Whether it opens, so that rights given back show as a change. Only a file is opened: opening
            // a pipe would wait for its other end.
            let opens = |m: &std::fs::Metadata| m.is_file() && std::fs::File::open(p).is_ok();
            let meta = std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok(), opens(&m)));
            (w.clone(), meta, Vec::new())
        }
        Watched::Folder(p) => {
            let mut names: Vec<String> = std::fs::read_dir(p)
                .map(|list| {
                    list.filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
                        .take(Limits::default().folder_entries)
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            (w.clone(), None, names)
        }
    }
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).into()
}

/// A file's bytes, before a byte order mark is dropped.
#[derive(Clone, Copy)]
struct Raw {
    size: u64,
    digest: [u8; 32],
}

/// A file's text: UTF-8, a byte order mark dropped. Never reads more than one byte past the limit.
fn read(path: &Path, limit: u64) -> Result<(String, Raw), LoadError> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => LoadError::Missing(path.to_path_buf()),
        _ => LoadError::Unreadable(path.to_path_buf(), e.to_string()),
    })?;
    if !meta.is_file() {
        return Err(LoadError::Unreadable(path.to_path_buf(), "it is not a file".into()));
    }
    if meta.len() > limit {
        return Err(LoadError::TooLarge(path.to_path_buf(), limit));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit.saturating_add(1)).read_to_end(&mut bytes))
        .map_err(|e| LoadError::Unreadable(path.to_path_buf(), e.to_string()))?;
    // The file may have grown since it was measured.
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if size > limit {
        return Err(LoadError::TooLarge(path.to_path_buf(), limit));
    }
    let raw = Raw { size, digest: digest(&bytes) };
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let text = std::str::from_utf8(body).map_err(|_| LoadError::Encoding(path.to_path_buf()))?;
    Ok((text.to_string(), raw))
}

struct Reader<'a> {
    options: Option<&'a LoadOptions>,
    config: Config,
    /// Files being read, followed through links: an include of one of them is a cycle.
    stack: Vec<PathBuf>,
    roots: Vec<PathBuf>,
    total: u64,
    entries: usize,
    /// The first `IgnoreUnknown` that applies to every host. A later one, or one in a block for some hosts,
    /// does not stop OpenSSH refusing the file.
    ignore_unknown: Option<String>,
    /// Names looked at for wildcards so far.
    looked: usize,
    stopped: bool,
}

impl<'a> Reader<'a> {
    fn new(options: Option<&'a LoadOptions>) -> Self {
        let roots = options
            .map(|o| o.roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).collect())
            .unwrap_or_default();
        Self {
            options,
            config: Config::default(),
            stack: Vec::new(),
            roots,
            total: 0,
            entries: 0,
            ignore_unknown: None,
            looked: 0,
            stopped: false,
        }
    }

    fn diag(&mut self, severity: Severity, code: Code, at: Option<Location>, message: String) {
        // More than anyone reads; and a hostile file could make millions.
        const MOST: usize = 2000;
        self.config.errors += usize::from(severity == Severity::Error);
        if self.config.diagnostics.len() >= MOST {
            return;
        }
        let file = at.and_then(|a| self.config.path(a.file)).map(Path::to_path_buf);
        self.config.diagnostics.push(Diagnostic { severity, code, file, line: at.map(|a| a.line), message });
    }

    /// Note how something looks, before reading it. The first look counts, and only that one is taken.
    fn watch(&mut self, w: Watched) {
        self.config.watched.entry(w).or_insert_with_key(look);
    }

    /// Note that a file or folder is not there, to notice when it is. Only under an approved folder, links
    /// followed. Looked at itself rather than through its folder's names: a link whose target is made later
    /// changes no name. Look for it once more afterwards: made just before this look, it would otherwise be
    /// neither read nor seen as a change.
    fn watch_missing(&mut self, path: &Path) {
        let nearest = path.ancestors().skip(1).find_map(|p| std::fs::canonicalize(p).ok());
        if nearest.is_some_and(|p| self.inside(&p)) {
            self.watch(Watched::File(path.to_path_buf()));
        }
    }

    /// Count a setting or a block towards the limit. `false` when there are too many.
    fn counted(&mut self, at: Location) -> bool {
        self.entries += 1;
        if self.entries <= self.options.map_or(Limits::default(), |o| o.limits).entries {
            return true;
        }
        let msg = "too many settings; the rest were not read".to_string();
        self.diag(Severity::Error, Code::TooManyEntries, Some(at), msg);
        self.stopped = true;
        false
    }

    /// Whether a block applies to every host: outside any block, or `Host *`.
    fn for_everyone(&self, block: BlockId) -> bool {
        let mut at = Some(block);
        while let Some(b) = at {
            let Some(block) = self.config.blocks.get(b) else { return false };
            let everyone = match &block.kind {
                BlockKind::Top => true,
                BlockKind::Host(p) => p.iter().any(|p| p == "*") && !p.iter().any(|p| p.starts_with('!')),
                BlockKind::Match(Ok(c)) => c.iter().all(|c| !c.negated && c.criterion == Criterion::All),
                BlockKind::Match(Err(_)) => false,
            };
            if !everyone {
                return false;
            }
            at = block.parent;
        }
        true
    }

    fn block(&mut self, block: Block) -> BlockId {
        self.config.blocks.push(block);
        let id = self.config.blocks.len().saturating_sub(1);
        self.config.items.push(Item::Enter(id));
        id
    }

    fn file(
        &mut self,
        path: &Path,
        parent: Option<BlockId>,
        depth: usize,
        included_from: Option<Location>,
        text: &str,
        Raw { size, digest }: Raw,
    ) {
        self.config.files.push(SourceFile { path: path.to_path_buf(), depth, included_from, size, digest });
        let file = self.config.files.len().saturating_sub(1);
        let start = Location { file, line: 1 };
        let top = self.block(Block {
            kind: BlockKind::Top,
            header: String::new(),
            at: start,
            parent,
            ignored: false,
            comments: Vec::new(),
        });
        let mut current = top;
        let lines: Vec<&str> = text.lines().collect();
        // For each line, whether the next line that is not a comment opens a block: one pass from the end.
        let mut opens = vec![false; lines.len()];
        let mut next = false;
        for (slot, line) in opens.iter_mut().zip(&lines).rev() {
            *slot = next;
            if !line.trim().starts_with('#') {
                next = lexer::split(line).ok().flatten().is_some_and(|l| l.key == "host" || l.key == "match");
            }
        }
        let mut comments: Vec<String> = Vec::new();
        let mut ignore_next = false;
        for (index, line) in lines.iter().enumerate() {
            if self.stopped {
                return;
            }
            let at = Location { file, line: index + 1 };
            let trimmed = line.trim();
            if let Some(comment) = trimmed.strip_prefix('#') {
                if comment.contains(IGNORE_MARK) {
                    // Right above a block marks that block; anywhere else, the block it is in.
                    if opens.get(index) == Some(&true) {
                        ignore_next = true;
                    } else if let Some(b) = self.config.blocks.get_mut(current) {
                        b.ignored = true;
                    }
                }
                comments.push(comment.trim().to_string());
                continue;
            }
            let parsed = match lexer::split(line) {
                Ok(Some(parsed)) => parsed,
                Ok(None) => {
                    comments.clear();
                    continue;
                }
                Err(LexError::Quotes) => {
                    self.diag(Severity::Error, Code::Quotes, Some(at), "a quote is never closed".into());
                    continue;
                }
                Err(LexError::NoArgument) => {
                    let word = trimmed.split([' ', '\t', '=']).next().unwrap_or_default();
                    let msg = format!("\"{}\" has no value", super::clean(word));
                    self.diag(Severity::Error, Code::MissingArgument, Some(at), msg);
                    continue;
                }
            };
            match parsed.key.as_str() {
                "host" | "match" => {
                    if !self.counted(at) {
                        return;
                    }
                    let ignored = std::mem::take(&mut ignore_next) || line.contains(IGNORE_MARK);
                    let kind = if parsed.key == "host" {
                        BlockKind::Host(parsed.args.clone())
                    } else {
                        let conditions = conditions(&parsed.args);
                        if let Err(why) = &conditions {
                            let msg = format!("Match {}: {why}", super::clean(&parsed.raw));
                            self.diag(Severity::Error, Code::BadMatch, Some(at), msg);
                        }
                        BlockKind::Match(conditions)
                    };
                    let comments = std::mem::take(&mut comments);
                    current = self.block(Block {
                        kind,
                        header: parsed.raw.clone(),
                        at,
                        parent: Some(top),
                        ignored,
                        comments,
                    });
                }
                "include" => {
                    comments.clear();
                    for pattern in &parsed.args {
                        self.include(pattern, at, current, depth);
                        self.config.items.push(Item::Resume(current));
                    }
                }
                _ => {
                    comments.clear();
                    self.entry(parsed, at, current);
                }
            }
        }
    }

    fn entry(&mut self, line: lexer::Line, at: Location, block: BlockId) {
        if !self.counted(at) {
            return;
        }
        let key = directives::key_of(&line.key);
        match directives::lookup(&line.key) {
            // Apple's own client reads this one; any other refuses it unless IgnoreUnknown names it.
            None if cfg!(target_os = "macos") && line.key == "usekeychain" => {}
            None => {
                let ignored = self.ignore_unknown.as_ref().is_some_and(|p| pattern::list(&line.key, p, true));
                let (severity, extra) = if ignored {
                    (Severity::Info, " (IgnoreUnknown names it)")
                } else {
                    (Severity::Error, "; OpenSSH refuses it")
                };
                let msg = format!("{} is not a directive Shellglow knows{extra}", super::clean(&line.name));
                self.diag(severity, Code::UnknownDirective, Some(at), msg);
            }
            Some(d) if d.support == Support::Deprecated => {
                let msg = format!("{} is obsolete and ignored", d.name);
                self.diag(Severity::Info, Code::DeprecatedDirective, Some(at), msg);
            }
            Some(d) => {
                if d.name == "IgnoreUnknown" && self.ignore_unknown.is_none() && self.for_everyone(block) {
                    self.ignore_unknown = line.args.first().cloned();
                }
                // OpenSSH refuses the file for this, whichever host it is about.
                if let Some(why) = directives::refused(d, &line.args) {
                    self.diag(Severity::Error, Code::BadValue, Some(at), why);
                }
            }
        }
        self.config.items.push(Item::Entry(Entry {
            key,
            name: line.name,
            args: line.args,
            raw: line.raw,
            at,
            block,
        }));
    }

    fn include(&mut self, pattern: &str, at: Location, block: BlockId, depth: usize) {
        let mut record = Include { at, pattern: pattern.to_string(), files: Vec::new() };
        let shown = super::clean(pattern);
        let Some(options) = self.options else {
            let msg = format!("The included file {shown} was not read. Import it too.");
            self.diag(Severity::Warning, Code::IncludeNotFollowed, Some(at), msg);
            self.config.includes.push(record);
            return;
        };
        let Some(base) = options.include_base.as_ref().filter(|_| !self.roots.is_empty()) else {
            let msg = format!("{shown} was not followed: this file is not from an approved folder");
            self.diag(Severity::Warning, Code::IncludeNotFollowed, Some(at), msg);
            self.config.includes.push(record);
            return;
        };
        let expanded = match pattern.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => match &options.home {
                Some(home) => home.join(rest.trim_start_matches(['/', '\\'])),
                None => {
                    let msg = format!("{shown} was not followed: there is no home folder for ~");
                    self.diag(Severity::Warning, Code::Expansion, Some(at), msg);
                    self.config.includes.push(record);
                    return;
                }
            },
            Some(_) => {
                let msg = format!("{shown} was not followed: ~user is only read for the signed-in user's ~");
                self.diag(Severity::Warning, Code::Expansion, Some(at), msg);
                self.config.includes.push(record);
                return;
            }
            None => PathBuf::from(pattern),
        };
        let full = if expanded.is_absolute() { expanded } else { base.join(expanded) };
        // In a Flatpak, the computer's `/etc/ssh` is at `/run/host/etc/ssh` (ADR 0017, item 8).
        let full = shellglow_osbind::host::system_file(&full);
        // By its text first: only looking at `\\server\share` would already contact that server.
        if !self.written_inside(&full) {
            let msg = format!("{shown} was not followed: it is outside the approved folders");
            self.diag(Severity::Warning, Code::IncludeOutside, Some(at), msg);
            self.config.includes.push(record);
            return;
        }
        let Some(found) = self.expand(&full, at, options.limits) else {
            self.config.includes.push(record);
            return;
        };
        if found.is_empty() {
            let msg = format!("{shown} matched no files");
            self.diag(Severity::Warning, Code::IncludeMissing, Some(at), msg);
        }
        for path in found {
            if self.stopped {
                break;
            }
            if self.follow(&path, at, block, depth, options) {
                record.files.push(path);
            }
        }
        self.config.includes.push(record);
    }

    /// Read one included file. Returns whether it was read.
    fn follow(
        &mut self,
        path: &Path,
        at: Location,
        block: BlockId,
        depth: usize,
        options: &LoadOptions,
    ) -> bool {
        let shown = path.display().to_string();
        // Before its links are followed, so a link changed while reading shows as a change afterwards.
        self.watch(Watched::File(path.to_path_buf()));
        let Ok(canonical) = std::fs::canonicalize(path) else {
            let msg = format!("{shown} could not be opened");
            self.diag(Severity::Warning, Code::Unreadable, Some(at), msg);
            return false;
        };
        if !self.inside(&canonical) {
            let msg = format!("{shown} was not followed: it is outside the approved folders");
            self.diag(Severity::Warning, Code::IncludeOutside, Some(at), msg);
            return false;
        }
        if self.stack.contains(&canonical) {
            let msg =
                format!("{shown} includes itself (directly or through other files); it was not read again");
            self.diag(Severity::Error, Code::IncludeCycle, Some(at), msg);
            return false;
        }
        if depth + 1 > options.limits.depth {
            let msg = format!("{shown} was not read: includes nest more than {} deep", options.limits.depth);
            self.diag(Severity::Error, Code::IncludeDepth, Some(at), msg);
            return false;
        }
        if self.config.files.len() >= options.limits.files {
            let msg = format!("{shown} was not read: more than {} files are included", options.limits.files);
            self.diag(Severity::Error, Code::TooManyFiles, Some(at), msg);
            self.stopped = true;
            return false;
        }
        let left = options.limits.total_bytes.saturating_sub(self.total);
        // The path that was checked, so a link changed since leads nowhere else.
        let (text, raw) = match read(&canonical, options.limits.file_bytes.min(left)) {
            Ok(read) => read,
            Err(LoadError::TooLarge(..)) if left < options.limits.file_bytes => {
                let msg = format!(
                    "{shown} was not read: the files together are over {} bytes",
                    options.limits.total_bytes
                );
                self.diag(Severity::Error, Code::TooLarge, Some(at), msg);
                self.stopped = true;
                return false;
            }
            Err(e) => {
                let code = match e {
                    LoadError::TooLarge(..) => Code::TooLarge,
                    LoadError::Encoding(_) => Code::Encoding,
                    _ => Code::Unreadable,
                };
                self.diag(Severity::Error, code, Some(at), e.to_string());
                return false;
            }
        };
        self.total = self.total.saturating_add(raw.size);
        self.stack.push(canonical);
        self.file(path, Some(block), depth + 1, Some(at), &text, raw);
        self.stack.pop();
        true
    }

    /// Whether a path is inside an approved folder as written, without touching the disk or the network.
    /// Links are followed and checked again in [`Self::follow`].
    fn written_inside(&self, path: &Path) -> bool {
        let Some(path) = plain(path) else { return false };
        let given = self.options.map(|o| o.roots.as_slice()).unwrap_or_default();
        given.iter().chain(&self.roots).filter_map(|r| plain(r)).any(|r| path.starts_with(r))
    }

    fn inside(&self, canonical: &Path) -> bool {
        self.roots.iter().any(|r| canonical.starts_with(r))
    }

    /// The files a path with wildcards names, sorted as `glob(3)` sorts them. Folders are only listed inside
    /// the approved ones. `None` when a folder could not be read or a limit was hit, which is reported: part
    /// of the files would be a different configuration.
    fn expand(&mut self, path: &Path, at: Location, limits: Limits) -> Option<Vec<PathBuf>> {
        let mut found = vec![PathBuf::new()];
        for part in path.components() {
            let word = part.as_os_str().to_string_lossy().into_owned();
            if !(matches!(part, Component::Normal(_)) && pattern::has_glob(&word)) {
                found.iter_mut().for_each(|p| p.push(part.as_os_str()));
                continue;
            }
            let glob = pattern::FileName::new(&word);
            let mut next = Vec::new();
            for folder in found {
                // A folder that is not there has no files, as for glob(3).
                let canonical = std::fs::canonicalize(&folder).ok().or_else(|| {
                    self.watch_missing(&folder);
                    std::fs::canonicalize(&folder).ok()
                });
                let Some(canonical) = canonical else { continue };
                if !self.inside(&canonical) {
                    let msg =
                        format!("{} was not listed: it is outside the approved folders", folder.display());
                    self.diag(Severity::Warning, Code::IncludeOutside, Some(at), msg);
                    continue;
                }
                self.watch(Watched::Folder(folder.clone()));
                if !canonical.is_dir() {
                    continue;
                }
                let names = match names_in(&canonical, limits.folder_entries) {
                    Ok(names) => names,
                    Err(why) => {
                        let msg = format!("{} could not be listed: {why}", folder.display());
                        self.diag(Severity::Error, Code::Unreadable, Some(at), msg);
                        return None;
                    }
                };
                self.looked = self.looked.saturating_add(names.len());
                next.extend(
                    names.iter().filter(|n| glob.matches(&n.to_string_lossy())).map(|n| folder.join(n)),
                );
                if self.looked > limits.names {
                    let msg = format!(
                        "the wildcards of the includes look at more than {} names; the rest was not read",
                        limits.names
                    );
                    self.diag(Severity::Error, Code::TooManyFiles, Some(at), msg);
                    self.stopped = true;
                    return None;
                }
            }
            found = next;
        }
        found.retain(|p| {
            p.exists() || {
                self.watch_missing(p);
                p.exists()
            }
        });
        found.sort_by(|a, b| a.to_string_lossy().as_bytes().cmp(b.to_string_lossy().as_bytes()));
        found.dedup();
        Some(found)
    }
}

/// A path with `.` and `..` worked out on the text alone, in lower case on Windows, for comparing; `None` if
/// it climbs above its start.
fn plain(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    return None;
                }
                out.pop();
            }
            _ if cfg!(windows) => out.push(part.as_os_str().to_string_lossy().to_lowercase()),
            _ => out.push(part.as_os_str()),
        }
    }
    Some(out)
}

/// The names in a folder, or why not all of them could be read.
fn names_in(folder: &Path, most: usize) -> Result<Vec<std::ffi::OsString>, String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(|e| e.to_string())? {
        if out.len() >= most {
            return Err(format!("it holds more than {most} names"));
        }
        out.push(entry.map_err(|e| e.to_string())?.file_name());
    }
    Ok(out)
}

/// A `Match` line's conditions, as `match_cfg_line` reads them.
fn conditions(args: &[String]) -> Result<Vec<Condition>, String> {
    let mut out = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let (negated, name) = match word.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, word.as_str()),
        };
        // The value may follow after `=` in the same word.
        let (name, inline) = match name.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string()).filter(|v| !v.is_empty())),
            None => (name, None),
        };
        let name = name.to_lowercase();
        if inline.is_some() && matches!(name.as_str(), "all" | "canonical" | "final") {
            return Err(format!("{name} takes no value"));
        }
        let criterion = match name.as_str() {
            "all" => Criterion::All,
            "canonical" => Criterion::Canonical,
            "final" => Criterion::Final,
            _ => {
                let arg = inline.or_else(|| words.next().cloned());
                let arg = arg.ok_or_else(|| format!("{name} needs a value"))?;
                match name.as_str() {
                    "exec" => Criterion::Exec(arg),
                    "localnetwork" => Criterion::LocalNetwork(arg),
                    "host" => Criterion::Host(arg),
                    "originalhost" => Criterion::OriginalHost(arg),
                    "user" => Criterion::User(arg),
                    "localuser" => Criterion::LocalUser(arg),
                    "tagged" => Criterion::Tagged(arg),
                    "version" => Criterion::Version(arg),
                    "sessiontype" => Criterion::SessionType(arg),
                    "command" => Criterion::Command(arg),
                    other => return Err(format!("{} is not a Match condition", super::clean(other))),
                }
            }
        };
        out.push(Condition { negated, criterion });
    }
    if out.is_empty() {
        return Err("it has no conditions".into());
    }
    // OpenSSH reads nothing after `all`, and refuses the line if there is something.
    if out.iter().rev().skip(1).any(|c| c.criterion == Criterion::All) {
        return Err("nothing may follow all".into());
    }
    Ok(out)
}
