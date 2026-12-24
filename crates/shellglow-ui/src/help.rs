// SPDX-License-Identifier: GPL-3.0-only
//! The help: a book of how Shellglow behaves, in a window of its own (ADR 0026).
//!
//! The book is written in a small markup of its own (`help/FORMAT.txt`), kept in the program, and read the
//! first time the window is opened, once per language. Nothing of it is read at start-up.

use crate::{HelpBlock, HelpLink, HelpRow, HelpWindow};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::{Rc, Weak};

/// The translations of the book, by folder under `help/` (and `i18n/`): the order of each chapter's texts.
const LANGUAGES: [&str; 4] = ["pt_PT", "de", "fr", "es"];

/// A chapter: its id, its English text, and its text in each of [`LANGUAGES`].
type Chapter = (&'static str, &'static str, [&'static str; 4]);

macro_rules! chapter {
    ($id:literal) => {
        (
            $id,
            include_str!(concat!("../help/en/", $id, ".md")),
            [
                include_str!(concat!("../help/pt_PT/", $id, ".md")),
                include_str!(concat!("../help/de/", $id, ".md")),
                include_str!(concat!("../help/fr/", $id, ".md")),
                include_str!(concat!("../help/es/", $id, ".md")),
            ],
        )
    };
}

/// The chapters, in their order.
const CHAPTERS: &[Chapter] = &[
    chapter!("start"),
    chapter!("hosts"),
    chapter!("terminal"),
    chapter!("files"),
    chapter!("forwards"),
    chapter!("snippets"),
    chapter!("scripts"),
    chapter!("keys"),
    chapter!("logs"),
    chapter!("tools"),
    chapter!("servers"),
    chapter!("vault"),
    chapter!("managers"),
    chapter!("ai"),
    chapter!("settings"),
    chapter!("updates"),
    chapter!("policies"),
    chapter!("shortcuts"),
    chapter!("trouble"),
];

/// The most pages a search lists.
const MOST_FOUND: usize = 200;

/// A piece of a line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Text(String),
    Bold(String),
    /// Words that go to another page, by its id.
    Link {
        text: String,
        to: String,
    },
}

/// One block of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A heading inside the page.
    Heading(String),
    Paragraph(Vec<Run>),
    Bullet(Vec<Run>),
    Numbered(u32, Vec<Run>),
}

/// One page of the book: a chapter (depth 1), a section (2) or a subsection (3).
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub depth: u8,
    /// "2", "2.3" or "2.3.1", counted when the book is put together.
    pub number: String,
    pub parent: Option<usize>,
    pub blocks: Vec<Block>,
    pub terms: Vec<String>,
    /// The title, words and index terms, in small letters without accents: what a search looks through.
    folded: String,
}

impl Page {
    /// Its words without the markup, paragraph by paragraph.
    pub fn text(&self) -> String {
        let mut out = Vec::new();
        for b in &self.blocks {
            out.push(match b {
                Block::Heading(t) => t.clone(),
                Block::Paragraph(r) | Block::Bullet(r) | Block::Numbered(_, r) => plain(r),
            });
        }
        out.join("\n")
    }
    /// The pages it links to, each once, in the order they come.
    pub fn links(&self) -> Vec<String> {
        let mut seen = Vec::new();
        for b in &self.blocks {
            if let Block::Paragraph(r) | Block::Bullet(r) | Block::Numbered(_, r) = b {
                for run in r {
                    if let Run::Link { to, .. } = run
                        && !seen.contains(to)
                    {
                        seen.push(to.clone());
                    }
                }
            }
        }
        seen
    }
}

/// Words without their markup.
pub fn plain(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| match r {
            Run::Text(t) | Run::Bold(t) | Run::Link { text: t, .. } => t.as_str(),
        })
        .collect()
}

/// Whether an id is made only of what ids may hold.
fn good_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Read one line's bold words and links. Markup that isn't closed stays as it was written.
pub fn inline(line: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut text = String::new();
    let mut rest = line;
    let flush = |text: &mut String, runs: &mut Vec<Run>| {
        if !text.is_empty() {
            runs.push(Run::Text(std::mem::take(text)));
        }
    };
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            flush(&mut text, &mut runs);
            runs.push(Run::Bold(after.get(..end).unwrap_or_default().to_string()));
            rest = after.get(end + 2..).unwrap_or_default();
            continue;
        }
        if let Some(after) = rest.strip_prefix('[')
            && let Some(close) = after.find("](#")
            && let Some(words) = after.get(..close)
            && !words.is_empty()
            && !words.contains('[')
        {
            let target = after.get(close + 3..).unwrap_or_default();
            if let Some(end) = target.find(')')
                && let Some(to) = target.get(..end)
                && good_id(to)
            {
                flush(&mut text, &mut runs);
                runs.push(Run::Link { text: words.to_string(), to: to.to_string() });
                rest = target.get(end + 1..).unwrap_or_default();
                continue;
            }
        }
        text.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    flush(&mut text, &mut runs);
    runs
}

/// A heading line: its level (1 to 4), its words and its id, if it has one.
fn heading(line: &str) -> Option<(u8, String, Option<String>)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    if !(1..=4).contains(&level) {
        return None;
    }
    let words = line.get(level..)?.strip_prefix(' ')?.trim();
    if let Some(open) = words.rfind("{#")
        && let Some(id) = words.get(open + 2..).and_then(|r| r.strip_suffix('}'))
    {
        let title = words.get(..open).unwrap_or_default().trim().to_string();
        return Some((level as u8, title, Some(id.to_string())));
    }
    Some((level as u8, words.to_string(), None))
}

/// A numbered list item: its number and its words.
fn numbered(line: &str) -> Option<(u32, &str)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let n = line.get(..digits)?.parse().ok()?;
    Some((n, line.get(digits..)?.strip_prefix(". ")?))
}

/// What a block being read so far is.
enum Open {
    Nothing,
    Paragraph(String),
    Bullet(String),
    Numbered(u32, String),
}

/// Read one chapter's file into its pages, without numbers. What is wrong with it is listed, and what can be
/// read is still read.
pub fn parse(source: &str) -> (Vec<Page>, Vec<String>) {
    let mut pages: Vec<Page> = Vec::new();
    let mut problems = Vec::new();
    let mut open = Open::Nothing;
    let close = |open: &mut Open, pages: &mut Vec<Page>| {
        let block = match std::mem::replace(open, Open::Nothing) {
            Open::Nothing => return,
            Open::Paragraph(t) => Block::Paragraph(inline(&t)),
            Open::Bullet(t) => Block::Bullet(inline(&t)),
            Open::Numbered(n, t) => Block::Numbered(n, inline(&t)),
        };
        if let Some(p) = pages.last_mut() {
            p.blocks.push(block);
        }
    };
    for (n, raw) in source.lines().enumerate() {
        let line = raw.trim_end();
        let at = n + 1;
        if let Some((level, title, id)) = heading(line) {
            close(&mut open, &mut pages);
            match (level, id) {
                (4, None) => match pages.last_mut() {
                    Some(p) => p.blocks.push(Block::Heading(title)),
                    None => problems.push(format!("line {at}: a heading before the first page")),
                },
                (1..=3, Some(id)) if good_id(&id) => {
                    pages.push(Page { id, title, depth: level, ..Default::default() });
                }
                _ => problems
                    .push(format!("line {at}: a heading needs an id, and only levels 1 to 3 have one")),
            }
            continue;
        }
        if line.trim().is_empty() {
            close(&mut open, &mut pages);
            continue;
        }
        if pages.is_empty() {
            problems.push(format!("line {at}: words before the first page"));
            continue;
        }
        if let Some(terms) = line.trim_start().strip_prefix("@index:") {
            close(&mut open, &mut pages);
            if let Some(p) = pages.last_mut() {
                p.terms.extend(terms.split(';').map(str::trim).filter(|t| !t.is_empty()).map(String::from));
            }
            continue;
        }
        if let Some(item) = line.strip_prefix("- ") {
            close(&mut open, &mut pages);
            open = Open::Bullet(item.trim().to_string());
            continue;
        }
        if let Some((number, item)) = numbered(line) {
            close(&mut open, &mut pages);
            open = Open::Numbered(number, item.trim().to_string());
            continue;
        }
        let more = line.trim();
        match &mut open {
            Open::Bullet(t) | Open::Numbered(_, t) if line.starts_with("  ") => {
                t.push(' ');
                t.push_str(more);
            }
            Open::Paragraph(t) => {
                t.push(' ');
                t.push_str(more);
            }
            _ => {
                close(&mut open, &mut pages);
                open = Open::Paragraph(more.to_string());
            }
        }
    }
    close(&mut open, &mut pages);
    (pages, problems)
}

/// Small letters, without accents: "Ligação" and "ligacao", "Schlüssel" and "schlussel", "Straße" and "strasse",
/// "cœur" and "coeur" are found alike. Only folded text is compared with folded text.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => out.push('u'),
            'ÿ' => out.push('y'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'ß' => out.push_str("ss"),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            other => out.push(other),
        }
    }
    out
}

/// The whole book in one language.
#[derive(Debug, Default)]
pub struct Book {
    pub pages: Vec<Page>,
}

impl Book {
    /// Put chapters together: their pages in order, numbered, each with its parent.
    pub fn from_chapters(chapters: Vec<Vec<Page>>) -> Self {
        let mut pages: Vec<Page> = Vec::new();
        let mut counts = [0u32; 3];
        let mut last: [Option<usize>; 3] = [None; 3];
        for page in chapters.into_iter().flatten() {
            let depth = usize::from(page.depth.clamp(1, 3));
            let level = depth - 1;
            if let Some(c) = counts.get_mut(level) {
                *c += 1;
            }
            for deeper in counts.iter_mut().skip(depth) {
                *deeper = 0;
            }
            let number = counts.iter().take(depth).map(u32::to_string).collect::<Vec<_>>().join(".");
            let parent = level.checked_sub(1).and_then(|p| last.get(p).copied().flatten());
            let at = pages.len();
            if let Some(l) = last.get_mut(level) {
                *l = Some(at);
            }
            for deeper in last.iter_mut().skip(depth) {
                *deeper = None;
            }
            let mut page = Page { number, parent, ..page };
            page.folded = fold(&format!("{}\n{}\n{}", page.title, page.text(), page.terms.join("\n")));
            pages.push(page);
        }
        Self { pages }
    }
    /// The book in a language (a translation folder name, "" for English). A page that isn't translated is
    /// shown in English; the order is the English one.
    pub fn load(language: &str) -> Self {
        Self::from_sources(language, CHAPTERS)
    }
    /// The book from chapters given as (name, English text, text in each of [`LANGUAGES`]).
    fn from_sources(language: &str, sources: &[(&str, &str, [&str; 4])]) -> Self {
        let which = LANGUAGES.iter().position(|l| *l == language);
        let chapters = sources
            .iter()
            .map(|(_, en, ours)| {
                let english = parse(en).0;
                match which.and_then(|i| ours.get(i)) {
                    Some(text) => translated(english, parse(text).0),
                    None => english,
                }
            })
            .collect();
        Self::from_chapters(chapters)
    }
    pub fn find(&self, id: &str) -> Option<usize> {
        self.pages.iter().position(|p| p.id == id)
    }
    /// The pages holding every word asked for (in their title, words or index terms): those with every word
    /// in their title first, then the others, each in the book's order.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let (mut titled, mut other) = (Vec::new(), Vec::new());
        for (i, p) in self.pages.iter().enumerate() {
            if !words.iter().all(|w| p.folded.contains(w.as_str())) {
                continue;
            }
            let title = fold(&p.title);
            if words.iter().all(|w| title.contains(w.as_str())) {
                titled.push(i);
            } else {
                other.push(i);
            }
        }
        titled.extend(other);
        titled.truncate(MOST_FOUND);
        titled
    }
    /// Every index term with the page it leads to, in alphabetical order; each page's title is a term too.
    /// Only terms holding `filter` (any case, any accents) are listed.
    pub fn index(&self, filter: &str) -> Vec<(String, usize)> {
        let want = fold(filter.trim());
        let mut all: Vec<(String, String, usize)> = Vec::new();
        for (i, p) in self.pages.iter().enumerate() {
            for term in p.terms.iter().chain(std::iter::once(&p.title)) {
                let key = fold(term);
                if key.contains(want.as_str()) && !all.iter().any(|(k, _, at)| *k == key && *at == i) {
                    all.push((key, term.clone(), i));
                }
            }
        }
        all.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        all.into_iter().map(|(_, term, at)| (term, at)).collect()
    }
}

/// A chapter's pages in the English order, each in the translation where it has one, in English where not.
pub fn translated(english: Vec<Page>, mut ours: Vec<Page>) -> Vec<Page> {
    english
        .into_iter()
        .map(|e| match ours.iter().position(|p| p.id == e.id) {
            Some(i) => {
                let p = ours.swap_remove(i);
                Page { depth: e.depth, ..p }
            }
            None => e,
        })
        .collect()
}

thread_local! {
    /// Books already read, by language: each is read once.
    static BOOKS: RefCell<Vec<(String, Rc<Book>)>> = const { RefCell::new(Vec::new()) };
}

/// The book in a language, read the first time it is asked for.
pub fn book(language: &str) -> Rc<Book> {
    BOOKS.with(|b| {
        if let Some((_, book)) = b.borrow().iter().find(|(l, _)| l == language) {
            return book.clone();
        }
        let book = Rc::new(Book::load(language));
        b.borrow_mut().push((language.to_string(), book.clone()));
        book
    })
}

/// Where the person is in the window.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// The page of the main window: "hosts", "terminal", "settings"...
    pub page: String,
    /// On Settings, the English name of the page of settings shown ("Vault", "Password managers", "About").
    pub group: String,
    /// The windows are covered by the lock.
    pub locked: bool,
    /// The host editor is open.
    pub sheet: bool,
    /// The help page of a dialog open over the window ("hosts-import", "ai-connect"...), the most specific of
    /// all; empty when none is.
    pub dialog: String,
    /// On Tools, which tool is shown (its place in `TOOLS`).
    pub tool: Option<usize>,
    /// On Local servers, which server is shown.
    pub server: Option<shellglow_core::servers::ServerKind>,
    /// Among the tabs, what the pane in front shows when it is a file: "document", "compare" or "bytes"; or
    /// "script" for a Lua script of the library.
    pub pane: &'static str,
}

/// The Tools page's tools in its order (the `list` of `Tools` in `api.slint`): each one's id there and
/// the page of the help about it.
pub const TOOLS: &[(&str, &str)] = &[
    ("ports", "tools-ports"),
    ("network", "tools-network"),
    ("ping", "tools-reach"),
    ("dns", "tools-lookup"),
    ("http", "tools-web"),
    ("whois", "tools-whois"),
    ("wake", "tools-wake"),
    ("subnet", "tools-subnet"),
    ("listen", "tools-listening"),
    ("processes", "tools-programs"),
    ("system", "tools-computer"),
    ("diff", "tools-compare-files"),
    ("folders", "tools-compare-folders"),
    ("duplicates", "tools-duplicates"),
    ("search", "tools-find"),
    ("convert", "tools-convert"),
];

/// The page of the help about one of the local servers.
pub fn server_section(kind: shellglow_core::servers::ServerKind) -> &'static str {
    use shellglow_core::servers::ServerKind as K;
    match kind {
        K::Http => "servers-http",
        K::Tftp => "servers-tftp",
        K::Ftp => "servers-ftp",
        K::Ssh => "servers-ssh",
        K::Telnet => "servers-telnet",
        K::Cron => "servers-scheduler",
        K::Dns => "servers-dns",
        K::Dhcp => "servers-dhcp",
        K::Iperf => "servers-speed",
        K::Ntp => "servers-ntp",
        K::Syslog => "servers-syslog",
    }
}

/// A settings page's name as part of an id: "File transfer" is "file-transfer".
fn slug(name: &str) -> String {
    name.split_whitespace().map(fold).collect::<Vec<_>>().join("-")
}

/// The page of the help that tells about a place in the window.
pub fn section_for(place: &Place) -> String {
    if place.locked {
        return "vault-lock".into();
    }
    // The most specific thing open comes first: a dialog, then the host editor, then what the page shows.
    if !place.dialog.is_empty() {
        return place.dialog.clone();
    }
    if place.sheet {
        return "hosts-add".into();
    }
    if place.page == "tools"
        && let Some((_, id)) = place.tool.and_then(|t| TOOLS.get(t))
    {
        return (*id).into();
    }
    if place.page == "servers"
        && let Some(kind) = place.server
    {
        return server_section(kind).into();
    }
    match (place.page.as_str(), place.pane) {
        ("terminal", "document" | "bytes") => return "files-edit".into(),
        ("terminal", "compare") => return "files-compare".into(),
        ("terminal", "script") => return "scripts-write".into(),
        _ => {}
    }
    match place.page.as_str() {
        "settings" if !place.group.is_empty() => format!("settings-{}", slug(&place.group)),
        p @ ("hosts" | "terminal" | "files" | "forwards" | "snippets" | "scripts" | "keys" | "logs"
        | "tools" | "servers" | "ai" | "settings") => p.into(),
        _ => "start".into(),
    }
}

/// What a dialog open in a window is, as flags read from it, in the order they cover each other (the last
/// opened over the others comes first).
#[derive(Debug, Clone, Copy, Default)]
pub struct Dialogs {
    /// A question while connecting: `Some(0)` a server's key, `Some(_)` a sign-in.
    pub ask: Option<i32>,
    pub update: bool,
    pub paste: bool,
    pub palette: bool,
    pub import: bool,
    pub ai_add: bool,
    pub passbolt: bool,
    pub bitwarden: bool,
    pub policies: bool,
    pub reservations: bool,
    pub forward: bool,
    pub snippet: bool,
    /// What a Lua script's run asks: its values, what it may do, or a question of its own.
    pub script: bool,
    /// A macro being changed.
    pub recorded: bool,
    /// The host editor's list of logins from password managers.
    pub form_logins: bool,
    pub find: bool,
}

/// The page of the help about the dialog on top, or "" when none is open.
pub fn dialog_section(d: &Dialogs) -> &'static str {
    match d {
        Dialogs { ask: Some(0), .. } => "terminal-server-keys",
        Dialogs { ask: Some(_), .. } => "hosts-sign-in",
        Dialogs { update: true, .. } => "updates-install",
        Dialogs { paste: true, .. } => "terminal-paste",
        Dialogs { palette: true, .. } => "start-palette",
        Dialogs { import: true, .. } => "hosts-import",
        Dialogs { ai_add: true, .. } => "ai-connect",
        Dialogs { passbolt: true, .. } => "managers-passbolt",
        Dialogs { bitwarden: true, .. } => "managers-bitwarden",
        Dialogs { policies: true, .. } => "policies-see",
        Dialogs { reservations: true, .. } => "servers-dhcp-reservations",
        Dialogs { forward: true, .. } => "forwards",
        Dialogs { script: true, .. } => "scripts-run",
        Dialogs { snippet: true, .. } => "snippets-write",
        Dialogs { recorded: true, .. } => "snippets-macros",
        Dialogs { form_logins: true, .. } => "hosts-managers",
        Dialogs { find: true, .. } => "terminal-find",
        _ => "",
    }
}

/// The dialogs open in a window. `sheet`: the host editor is open there (its list of logins belongs to it).
fn open_dialog(a: &crate::Api<'_>, sheet: bool) -> &'static str {
    dialog_section(&Dialogs {
        ask: a.get_asking().then(|| a.get_ask().kind),
        update: a.get_update_open(),
        paste: a.get_paste_open(),
        palette: a.get_palette_open(),
        import: a.get_import_step() > 0,
        ai_add: a.get_ai_add_open(),
        passbolt: a.get_passbolt_open(),
        bitwarden: a.get_bitwarden_open(),
        policies: a.get_policies_open(),
        reservations: a.get_reservations_open(),
        forward: a.get_forward_open(),
        snippet: a.get_snippet_open(),
        script: a.get_script_form_open(),
        recorded: a.get_macro_open(),
        form_logins: sheet && a.get_form_logins_open(),
        find: a.get_find_open() && a.get_page() == "terminal",
    })
}

/// Characters that mean something to the text drawn by the window: each is written after a backslash, so it
/// is shown as itself.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A line's runs as the styled text the window draws.
pub fn styled_source(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| match r {
            Run::Text(t) => escape(t),
            Run::Bold(t) if t.trim().is_empty() => escape(t),
            Run::Bold(t) => format!("**{}**", escape(t)),
            Run::Link { text, to } => format!("[{}](#{to})", escape(text)),
        })
        .collect()
}

fn styled(runs: &[Run]) -> slint::StyledText {
    slint::StyledText::from_markdown(&styled_source(runs))
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(&plain(runs)))
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// The help window and where it is in the book.
pub struct Viewer {
    pub window: HelpWindow,
    book: RefCell<Rc<Book>>,
    /// Chapters and sections opened in the Contents tree, by page.
    open: RefCell<BTreeSet<usize>>,
    /// The pages shown, for Back and Forward, and where in that list the one shown is.
    history: RefCell<Vec<usize>>,
    at: Cell<usize>,
    /// The page each row of the tree shows.
    rows: RefCell<Vec<usize>>,
}

impl Viewer {
    /// A new help window (not shown yet) at the book's first page.
    pub fn new(book: Rc<Book>) -> Option<Rc<Self>> {
        let window = HelpWindow::new().ok()?;
        let v = Rc::new(Self {
            window,
            book: RefCell::new(book),
            open: RefCell::default(),
            history: RefCell::default(),
            at: Cell::new(0),
            rows: RefCell::default(),
        });
        let w = &v.window;
        let me = Rc::downgrade(&v);
        let on = |f: fn(&Viewer)| {
            let me: Weak<Viewer> = me.clone();
            move || {
                if let Some(v) = me.upgrade() {
                    f(&v);
                }
            }
        };
        w.on_back(on(Viewer::back));
        w.on_forward(on(Viewer::forward));
        w.on_close(on(Viewer::close));
        // macOS: the app menu is the main window's, whichever window has it.
        w.set_app_menu_shown(crate::keys::APP_MENU);
        w.on_app_menu(|what| crate::ui::with_ui(|ui| ui.app_menu(&what)));
        let m = me.clone();
        w.on_open(move |page| {
            if let Some(v) = m.upgrade() {
                v.open_row(page);
            }
        });
        let m = me.clone();
        w.on_toggle(move |page| {
            if let Some(v) = m.upgrade() {
                v.toggle(page);
            }
        });
        let m = me.clone();
        w.on_link(move |to| {
            if let Some(v) = m.upgrade() {
                v.go(to.trim_start_matches('#'));
            }
        });
        let m = me.clone();
        w.on_search(move |q| {
            if let Some(v) = m.upgrade() {
                v.search(&q);
            }
        });
        let m = me.clone();
        w.on_index_find(move |q| {
            if let Some(v) = m.upgrade() {
                v.index(&q);
            }
        });
        let m = me.clone();
        w.on_tree_key(move |k| m.upgrade().is_some_and(|v| v.tree_key(&k)));
        v.index("");
        // The first page until one is asked for; it isn't one to go back to.
        v.draw();
        Some(v)
    }
    /// Put the window away (Escape). It keeps its place, so F1 brings it back as it was.
    pub fn close(&self) {
        let _ = self.window.hide();
    }
    /// The id of the page shown.
    pub fn current(&self) -> String {
        let page = self.history.borrow().get(self.at.get()).copied().unwrap_or(0);
        self.book.borrow().pages.get(page).map(|p| p.id.clone()).unwrap_or_default()
    }
    /// The same place in another language's book.
    pub fn set_book(&self, book: Rc<Book>) {
        if Rc::ptr_eq(&self.book.borrow(), &book) {
            return;
        }
        let id = self.current();
        *self.book.borrow_mut() = book;
        self.open.borrow_mut().clear();
        self.history.borrow_mut().clear();
        self.at.set(0);
        self.index(&self.window.get_index_filter());
        self.search(&self.window.get_query());
        let at = self.book.borrow().find(&id).unwrap_or(0);
        self.show(at, true);
    }
    /// Show the page with this id, opened in the tree if it is a chapter; an id the book doesn't have shows its
    /// first page.
    pub fn go(&self, id: &str) {
        let at = self.book.borrow().find(id).unwrap_or(0);
        self.open_row(at as i32);
    }
    /// A row of a list was opened: its page is shown, and a closed chapter opens.
    fn open_row(&self, page: i32) {
        let Ok(page) = usize::try_from(page) else { return };
        let has_kids = self.book.borrow().pages.iter().any(|p| p.parent == Some(page));
        if has_kids {
            self.open.borrow_mut().insert(page);
        }
        self.show(page, true);
    }
    fn toggle(&self, page: i32) {
        let Ok(page) = usize::try_from(page) else { return };
        {
            let mut open = self.open.borrow_mut();
            if !open.remove(&page) {
                open.insert(page);
            }
        }
        self.tree();
    }
    pub fn back(&self) {
        if self.at.get() > 0 {
            self.at.set(self.at.get() - 1);
            self.draw();
        }
    }
    pub fn forward(&self) {
        if self.at.get() + 1 < self.history.borrow().len() {
            self.at.set(self.at.get() + 1);
            self.draw();
        }
    }
    /// Show a page, remembering it for Back unless it is the one already shown.
    fn show(&self, page: usize, remember: bool) {
        if remember {
            let mut h = self.history.borrow_mut();
            if h.get(self.at.get()) != Some(&page) {
                let keep = if h.is_empty() { 0 } else { self.at.get() + 1 };
                h.truncate(keep);
                h.push(page);
                self.at.set(h.len() - 1);
            }
        }
        self.draw();
    }
    /// Put the page shown on screen, with its chapters open in the tree.
    fn draw(&self) {
        let book = self.book.borrow().clone();
        let page_at = self.history.borrow().get(self.at.get()).copied().unwrap_or(0);
        let Some(page) = book.pages.get(page_at) else { return };
        let mut up = page.parent;
        while let Some(p) = up {
            self.open.borrow_mut().insert(p);
            up = book.pages.get(p).and_then(|x| x.parent);
        }
        let w = &self.window;
        w.set_page(page_at as i32);
        w.set_number(page.number.clone().into());
        w.set_heading(page.title.clone().into());
        let blocks: Vec<HelpBlock> = page
            .blocks
            .iter()
            .map(|b| match b {
                Block::Heading(t) => HelpBlock {
                    kind: 0,
                    text: slint::StyledText::from_plain_text(t),
                    plain: t.into(),
                    mark: SharedString::new(),
                },
                Block::Paragraph(r) => {
                    HelpBlock { kind: 1, text: styled(r), plain: plain(r).into(), mark: SharedString::new() }
                }
                Block::Bullet(r) => {
                    HelpBlock { kind: 2, text: styled(r), plain: plain(r).into(), mark: "•".into() }
                }
                Block::Numbered(n, r) => HelpBlock {
                    kind: 2,
                    text: styled(r),
                    plain: plain(r).into(),
                    mark: format!("{n}.").into(),
                },
            })
            .collect();
        w.set_blocks(model(blocks));
        let related: Vec<HelpLink> = page
            .links()
            .iter()
            .filter_map(|id| book.find(id))
            .filter_map(|i| {
                let p = book.pages.get(i)?;
                Some(HelpLink {
                    page: i as i32,
                    term: p.title.clone().into(),
                    detail: p.number.clone().into(),
                })
            })
            .collect();
        w.set_related(model(related));
        w.set_can_back(self.at.get() > 0);
        w.set_can_forward(self.at.get() + 1 < self.history.borrow().len());
        self.tree();
    }
    /// The Contents tree: every chapter, and the pages of the open ones.
    fn tree(&self) {
        let book = self.book.borrow().clone();
        let open = self.open.borrow().clone();
        let shown = self.history.borrow().get(self.at.get()).copied();
        let mut rows = Vec::new();
        let mut pages = Vec::new();
        for (i, p) in book.pages.iter().enumerate() {
            // Shown when every page above it is open.
            let mut up = p.parent;
            let mut visible = true;
            while let Some(u) = up {
                if !open.contains(&u) {
                    visible = false;
                    break;
                }
                up = book.pages.get(u).and_then(|x| x.parent);
            }
            if !visible {
                continue;
            }
            let kids = book.pages.iter().any(|x| x.parent == Some(i));
            pages.push(i);
            rows.push(HelpRow {
                page: i as i32,
                number: p.number.clone().into(),
                title: p.title.clone().into(),
                depth: i32::from(p.depth) - 1,
                kids,
                open: kids && open.contains(&i),
            });
        }
        let row = shown.and_then(|s| pages.iter().position(|p| *p == s)).map_or(-1, |r| r as i32);
        *self.rows.borrow_mut() = pages;
        self.window.set_rows(model(rows));
        self.window.set_current_row(row);
    }
    /// A key pressed in the Contents tree: arrows move and open or close, Enter opens or closes a chapter.
    fn tree_key(&self, key: &str) -> bool {
        let rows = self.rows.borrow().clone();
        let row = usize::try_from(self.window.get_current_row()).ok();
        let book = self.book.borrow().clone();
        let page = row.and_then(|r| rows.get(r)).copied();
        let kids = |p: usize| book.pages.iter().any(|x| x.parent == Some(p));
        let target = match (key, row, page) {
            ("up", Some(r), _) => r.checked_sub(1).and_then(|r| rows.get(r)).copied(),
            ("down", Some(r), _) => rows.get(r + 1).copied(),
            ("up" | "down" | "home", None, _) | ("home", _, _) => rows.first().copied(),
            ("end", _, _) => rows.last().copied(),
            ("right", _, Some(p)) if kids(p) => {
                if self.open.borrow().contains(&p) {
                    row.and_then(|r| rows.get(r + 1)).copied()
                } else {
                    self.toggle(p as i32);
                    return true;
                }
            }
            ("left", _, Some(p)) => {
                if kids(p) && self.open.borrow().contains(&p) {
                    self.toggle(p as i32);
                    return true;
                }
                book.pages.get(p).and_then(|x| x.parent)
            }
            ("enter", _, Some(p)) => {
                if kids(p) {
                    self.toggle(p as i32);
                }
                return true;
            }
            _ => return false,
        };
        if let Some(t) = target {
            self.show(t, true);
        }
        true
    }
    fn search(&self, query: &str) {
        let book = self.book.borrow().clone();
        let found: Vec<HelpLink> = book
            .search(query)
            .into_iter()
            .filter_map(|i| {
                let p = book.pages.get(i)?;
                Some(HelpLink {
                    page: i as i32,
                    term: p.title.clone().into(),
                    detail: p.number.clone().into(),
                })
            })
            .collect();
        self.window.set_searched(!query.trim().is_empty());
        self.window.set_found(model(found));
    }
    fn index(&self, filter: &str) {
        let book = self.book.borrow().clone();
        let terms: Vec<HelpLink> = book
            .index(filter)
            .into_iter()
            .filter_map(|(term, i)| {
                let p = book.pages.get(i)?;
                Some(HelpLink { page: i as i32, term: term.into(), detail: p.title.clone().into() })
            })
            .collect();
        self.window.set_terms(model(terms));
    }
}

impl crate::ui::Ui {
    /// Where the person is: the page of the window being worked in, and on Settings which of its pages.
    pub fn help_place(&self) -> Place {
        let a = self.api();
        let page = a.get_page().to_string();
        let mut group = String::new();
        if page == "settings" {
            let at = usize::try_from(a.get_setting_group()).unwrap_or(0);
            // Pages are known by their ids (`nav::MENU`), never by what they are called in the person's language.
            group = self.state.borrow().setting_groups.get(at).cloned().unwrap_or_default();
        }
        // The host editor is only in the main window.
        let sheet = self.win.get() == 0 && self.app.global::<crate::Api>().get_sheet_open();
        let tool = (page == "tools").then(|| usize::try_from(a.get_tool_at()).ok()).flatten();
        let server = (page == "servers")
            .then(|| usize::try_from(a.get_server_at()).ok())
            .flatten()
            .and_then(|i| shellglow_core::servers::setup::KINDS.get(i))
            .map(|(k, _)| *k);
        let front = self.active().and_then(|id| self.document(&id));
        let script = front.as_ref().is_some_and(|d| d.script.borrow().is_some());
        let pane = match front.map(|d| d.view()) {
            Some(crate::doc::View::Text) if script => "script",
            Some(crate::doc::View::Text) => "document",
            Some(crate::doc::View::Compare) => "compare",
            Some(crate::doc::View::Bytes) => "bytes",
            None => "",
        };
        Place {
            page,
            group,
            locked: self.is_locked(),
            sheet,
            dialog: open_dialog(&a, sheet).into(),
            tool,
            server,
            pane,
        }
    }
    /// Open the help at the page about where the person is, or bring it forward there if it is open.
    pub fn help_open(&self) {
        let id = section_for(&self.help_place());
        let book = book(&crate::ui::language(&self.core.settings.text("ui.language")));
        let had = self.help.borrow().clone();
        let viewer = match had {
            Some(v) => {
                v.set_book(book);
                v
            }
            None => {
                let Some(v) = Viewer::new(book) else { return };
                // Its Back and Forward keys are the shortcuts' (ADR 0033).
                v.window.on_chord(|text, c, al, s, m| {
                    let mut id = "";
                    crate::ui::with_ui(|ui| {
                        id = crate::keys::help_chord(&ui.core.shortcuts(), &text, c, al, s, m);
                    });
                    id.into()
                });
                *self.help.borrow_mut() = Some(v.clone());
                self.dress_help(crate::system_is_dark(&self.app));
                v
            }
        };
        viewer.go(&id);
        self.show_key_hints();
        viewer.window.invoke_show_tab(0);
        let _ = viewer.window.show();
        crate::raise(viewer.window.window());
    }
    /// The help window follows the main one's look and language.
    pub fn dress_help(&self, dark: bool) {
        let Some(v) = self.help.borrow().clone() else { return };
        self.dress_one(v.window.global::<crate::Theme>(), None, dark);
        v.set_book(book(&crate::ui::language(&self.core.settings.text("ui.language"))));
    }
    /// Close the help window, when the main one goes.
    pub fn help_close(&self) {
        if let Some(v) = self.help.borrow().as_ref() {
            let _ = v.window.hide();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_make_numbered_pages_with_parents() {
        let (a, problems) = parse("# One {#one}\nIntro.\n## Two {#two}\n### Three {#three}\n#### Inside\n");
        assert!(problems.is_empty(), "{problems:?}");
        let (b, _) = parse("# Four {#four}\n## Five {#five}\n");
        let book = Book::from_chapters(vec![a, b]);
        let got: Vec<(&str, &str, Option<usize>)> =
            book.pages.iter().map(|p| (p.id.as_str(), p.number.as_str(), p.parent)).collect();
        assert_eq!(
            got,
            [
                ("one", "1", None),
                ("two", "1.1", Some(0)),
                ("three", "1.1.1", Some(1)),
                ("four", "2", None),
                ("five", "2.1", Some(3))
            ]
        );
        assert_eq!(book.pages[2].blocks, [Block::Heading("Inside".into())]);
        assert_eq!(book.pages[0].title, "One");
    }

    #[test]
    fn a_heading_without_an_id_is_named_as_a_problem() {
        let (_, problems) = parse("# One\n");
        assert_eq!(problems.len(), 1);
        let (_, problems) = parse("words first\n# One {#one}\n");
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn paragraphs_join_lines_and_lists_keep_their_items() {
        let src = "# P {#p}\nFirst line\nsecond line.\n\n- one\n  more of one\n- two\n1. first\n2. second\nAfter.\n";
        let (pages, problems) = parse(src);
        assert!(problems.is_empty());
        assert_eq!(
            pages[0].blocks,
            [
                Block::Paragraph(vec![Run::Text("First line second line.".into())]),
                Block::Bullet(vec![Run::Text("one more of one".into())]),
                Block::Bullet(vec![Run::Text("two".into())]),
                Block::Numbered(1, vec![Run::Text("first".into())]),
                Block::Numbered(2, vec![Run::Text("second".into())]),
                Block::Paragraph(vec![Run::Text("After.".into())]),
            ]
        );
    }

    #[test]
    fn bold_and_links_are_read_and_unclosed_markup_stays() {
        assert_eq!(
            inline("Press **Ctrl+K** or see [the vault](#vault)."),
            [
                Run::Text("Press ".into()),
                Run::Bold("Ctrl+K".into()),
                Run::Text(" or see ".into()),
                Run::Link { text: "the vault".into(), to: "vault".into() },
                Run::Text(".".into()),
            ]
        );
        assert_eq!(
            inline("a ** b [c](http://x) [d](#Bad)"),
            [Run::Text("a ** b [c](http://x) [d](#Bad)".into())]
        );
    }

    #[test]
    fn index_terms_are_kept_and_not_shown() {
        let (pages, _) = parse("# P {#p}\nWords.\n@index: vault; PIN\n@index: lock\n");
        assert_eq!(pages[0].terms, ["vault", "PIN", "lock"]);
        assert_eq!(pages[0].blocks.len(), 1);
    }

    #[test]
    fn the_window_s_text_shows_every_character_as_written() {
        let runs = inline("Use <b>, 1. and #tags with **bold** and [a link](#x).");
        let source = styled_source(&runs);
        assert!(source.contains("**bold**") && source.contains("[a link](#x)"));
        assert!(source.contains("\\<b\\>") && source.contains("1\\.") && source.contains("\\#tags"));
        // The window's own reader takes it as it is.
        assert!(slint::StyledText::from_markdown(&source).is_ok());
    }

    fn little() -> Book {
        let (a, _) = parse(
            "# Vault {#vault}\nThe vault keeps passwords and keys.\n@index: secrets\n## Lock {#vault-lock}\nThe lock screen asks for the PIN.\n",
        );
        let (b, _) = parse(
            "# Ligações {#links}\nUma ligação segura.\n## Keys and vault {#keys}\nPut a key on a host.\n",
        );
        Book::from_chapters(vec![a, b])
    }

    #[test]
    fn search_needs_every_word_and_puts_titles_first() {
        let book = little();
        assert_eq!(book.search("vault"), [0, 3]);
        // A page with the word in its title comes before one with it only in its words.
        assert_eq!(book.search("key"), [3, 0]);
        assert_eq!(book.search("lock pin"), [1]);
        assert_eq!(book.search("pin nothing"), Vec::<usize>::new());
        assert_eq!(book.search("   "), Vec::<usize>::new());
        // Accents and case don't matter; index terms are searched too.
        assert_eq!(book.search("LIGACAO"), [2]);
        assert_eq!(book.search("secrets"), [0]);
    }

    #[test]
    fn the_index_lists_terms_and_titles_in_order() {
        let book = little();
        let all: Vec<String> = book.index("").into_iter().map(|(t, _)| t).collect();
        assert_eq!(all, ["Keys and vault", "Ligações", "Lock", "secrets", "Vault"]);
        assert_eq!(book.index("sec"), [("secrets".to_string(), 0)]);
    }

    #[test]
    fn places_map_to_pages() {
        let at =
            |page: &str, group: &str| Place { page: page.into(), group: group.into(), ..Default::default() };
        assert_eq!(section_for(&at("keys", "")), "keys");
        assert_eq!(section_for(&at("settings", "Vault")), "settings-vault");
        assert_eq!(section_for(&at("settings", "File transfer")), "settings-file-transfer");
        assert_eq!(section_for(&at("nowhere", "")), "start");
        assert_eq!(section_for(&Place { locked: true, ..at("keys", "") }), "vault-lock");
        assert_eq!(section_for(&Place { sheet: true, ..at("hosts", "") }), "hosts-add");
        // A file in the pane in front has its own page; on another page it is not what is looked at.
        assert_eq!(section_for(&Place { pane: "document", ..at("terminal", "") }), "files-edit");
        assert_eq!(section_for(&Place { pane: "bytes", ..at("terminal", "") }), "files-edit");
        assert_eq!(section_for(&Place { pane: "compare", ..at("terminal", "") }), "files-compare");
        assert_eq!(section_for(&Place { pane: "compare", ..at("hosts", "") }), "hosts");
        // A script in the pane in front, the Scripts page, and what a run asks.
        assert_eq!(section_for(&Place { pane: "script", ..at("terminal", "") }), "scripts-write");
        assert_eq!(section_for(&at("scripts", "")), "scripts");
        assert_eq!(dialog_section(&Dialogs { script: true, ..Default::default() }), "scripts-run");
    }

    /// Every place in the window, from the window's own description of its pages and the settings it shows.
    fn every_place() -> Vec<Place> {
        let app = include_str!("../ui/app.slint");
        let mut places = Vec::new();
        for part in app.split("RailItem { page: \"").skip(1) {
            let page = part.split('"').next().unwrap_or_default();
            places.push(Place { page: page.into(), ..Default::default() });
        }
        assert!(places.len() >= 11, "the rail's pages weren't found");
        for p in crate::nav::pages() {
            places.push(Place { page: "settings".into(), group: p.id.into(), ..Default::default() });
        }
        places.push(Place { locked: true, ..Default::default() });
        places.push(Place { page: "hosts".into(), sheet: true, ..Default::default() });
        for t in 0..TOOLS.len() {
            places.push(Place { page: "tools".into(), tool: Some(t), ..Default::default() });
        }
        for kind in shellglow_core::servers::ServerKind::ALL {
            places.push(Place { page: "servers".into(), server: Some(kind), ..Default::default() });
        }
        for pane in ["document", "compare", "bytes"] {
            places.push(Place { page: "terminal".into(), pane, ..Default::default() });
        }
        for d in every_dialog() {
            places.push(Place {
                page: "hosts".into(),
                dialog: dialog_section(&d).into(),
                ..Default::default()
            });
        }
        places
    }

    /// Each dialog open on its own.
    fn every_dialog() -> Vec<Dialogs> {
        let none = Dialogs::default();
        vec![
            Dialogs { ask: Some(0), ..none },
            Dialogs { ask: Some(1), ..none },
            Dialogs { update: true, ..none },
            Dialogs { paste: true, ..none },
            Dialogs { palette: true, ..none },
            Dialogs { import: true, ..none },
            Dialogs { ai_add: true, ..none },
            Dialogs { passbolt: true, ..none },
            Dialogs { bitwarden: true, ..none },
            Dialogs { policies: true, ..none },
            Dialogs { reservations: true, ..none },
            Dialogs { forward: true, ..none },
            Dialogs { snippet: true, ..none },
            Dialogs { recorded: true, ..none },
            Dialogs { form_logins: true, ..none },
            Dialogs { find: true, ..none },
        ]
    }

    #[test]
    fn every_command_line_option_is_explained_in_every_language() {
        let options: BTreeSet<&str> = shellglow_core::cli::HELP
            .split_whitespace()
            .filter(|w| w.starts_with("--"))
            .map(|w| w.trim_end_matches(','))
            .collect();
        assert!(options.len() > 15 && options.contains("--run-macro"));
        for language in std::iter::once("").chain(LANGUAGES) {
            let book = Book::load(language);
            let page = book.find("trouble-command-line").and_then(|i| book.pages.get(i)).unwrap();
            let text = format!("{:?}", page.blocks);
            for o in &options {
                assert!(text.contains(&format!("\"{o}\"")), "{language}: {o}");
            }
        }
    }

    #[test]
    fn every_tool_on_the_tools_page_has_a_page_of_its_own() {
        // The tools in the window's own order, read from its description.
        let pages = include_str!("../ui/api.slint");
        let list = pages.split("export global Tools {").nth(1).and_then(|p| p.split("];").next()).unwrap();
        let ids: Vec<&str> = list.split("{ id: \"").skip(1).filter_map(|p| p.split('"').next()).collect();
        let ours: Vec<&str> = TOOLS.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ours, "TOOLS follows the Tools page's list");
        let book = Book::load("");
        let mut seen = BTreeSet::new();
        for (t, (id, section)) in TOOLS.iter().enumerate() {
            assert!(book.find(section).is_some(), "{id} wants {section}");
            assert!(seen.insert(*section), "{section} is used twice");
            let at = Place { page: "tools".into(), tool: Some(t), ..Default::default() };
            assert_eq!(section_for(&at), *section);
        }
        // Network scan is the one the person asked about: 10.2, since Scripts became chapter 7.
        let at = Place { page: "tools".into(), tool: Some(1), ..Default::default() };
        let page = book.find(&section_for(&at)).and_then(|i| book.pages.get(i)).unwrap();
        assert_eq!((page.id.as_str(), page.number.as_str()), ("tools-network", "10.2"));
        // A tool the list doesn't have: the chapter.
        assert_eq!(
            section_for(&Place { page: "tools".into(), tool: Some(99), ..Default::default() }),
            "tools"
        );
    }

    #[test]
    fn every_server_and_dialog_has_its_own_page() {
        let book = Book::load("");
        let mut seen = BTreeSet::new();
        for kind in shellglow_core::servers::ServerKind::ALL {
            let at = Place { page: "servers".into(), server: Some(kind), ..Default::default() };
            let id = section_for(&at);
            assert!(book.find(&id).is_some(), "{kind:?} wants {id}");
            assert!(seen.insert(id), "{kind:?} shares its page");
        }
        for d in every_dialog() {
            let id = dialog_section(&d);
            assert!(!id.is_empty() && book.find(id).is_some(), "{d:?} wants {id}");
        }
        assert_eq!(dialog_section(&Dialogs::default()), "");
        // A dialog comes before the page under it and the host editor; the lock before everything.
        let over = Place {
            page: "tools".into(),
            tool: Some(0),
            sheet: true,
            dialog: "hosts-import".into(),
            ..Default::default()
        };
        assert_eq!(section_for(&over), "hosts-import");
        assert_eq!(section_for(&Place { dialog: String::new(), ..over.clone() }), "hosts-add");
        assert_eq!(section_for(&Place { locked: true, ..over }), "vault-lock");
        // The question on top comes first.
        let both = Dialogs { ask: Some(0), import: true, ..Dialogs::default() };
        assert_eq!(dialog_section(&both), "terminal-server-keys");
    }

    #[test]
    fn every_place_in_the_window_has_a_page_in_every_language() {
        for language in std::iter::once("").chain(LANGUAGES) {
            let book = Book::load(language);
            for place in every_place() {
                let id = section_for(&place);
                assert!(book.find(&id).is_some(), "{language}: {place:?} wants {id}");
            }
        }
    }

    #[test]
    fn every_language_has_the_same_pages_and_every_file_reads_cleanly() {
        let ids = |pages: &[Page]| pages.iter().map(|p| (p.id.clone(), p.depth)).collect::<Vec<_>>();
        let mut all = BTreeSet::new();
        for (name, en, ours) in CHAPTERS {
            let (e, pe) = parse(en);
            assert!(pe.is_empty(), "{name}: {pe:?}");
            for (language, text) in LANGUAGES.iter().zip(ours) {
                let (p, pp) = parse(text);
                assert!(pp.is_empty(), "{language}/{name}: {pp:?}");
                assert_eq!(ids(&e), ids(&p), "{language}/{name}: differs from the English");
            }
            assert_eq!(e.first().map(|p| p.id.as_str()), Some(*name), "{name} starts with its own chapter");
            for page in &e {
                assert!(all.insert(page.id.clone()), "{} is used twice", page.id);
                assert!(!page.blocks.is_empty(), "{} has no words", page.id);
            }
        }
        // Every link goes somewhere, in every language.
        for language in std::iter::once("").chain(LANGUAGES) {
            let book = Book::load(language);
            for page in &book.pages {
                for to in page.links() {
                    assert!(all.contains(&to), "{language}: {} links to {to}, which isn't there", page.id);
                }
            }
        }
    }

    #[test]
    fn search_ignores_accents_in_every_language() {
        assert_eq!(fold("Ligação"), "ligacao");
        assert_eq!(fold("Schlüssel Straße"), "schlussel strasse");
        assert_eq!(fold("Cœur à l'île"), "coeur a l'ile");
    }

    #[test]
    fn a_missing_translation_is_shown_in_english() {
        let (english, _) = parse("# One {#one}\nOne.\n## Two {#two}\nTwo.\n");
        let (ours, _) = parse("# Um {#one}\nUm.\n");
        let titles: Vec<String> = translated(english, ours).into_iter().map(|p| p.title).collect();
        assert_eq!(titles, ["Um", "Two"]);
        // A book read in Portuguese takes the same way, and English reads only the English text.
        let sources =
            [("x", "# One {#one}\nOne.\n## Two {#two}\nTwo.\n", ["# Um {#one}\nUm.\n", "", "", ""])];
        let titles = |b: Book| b.pages.into_iter().map(|p| p.title).collect::<Vec<_>>();
        assert_eq!(titles(Book::from_sources("pt_PT", &sources)), ["Um", "Two"]);
        assert_eq!(titles(Book::from_sources("", &sources)), ["One", "Two"]);
        // The real book: as many pages in every language, and translated where it is.
        let en = Book::load("");
        for language in LANGUAGES {
            let ours = Book::load(language);
            assert_eq!(en.pages.len(), ours.pages.len(), "{language}");
            assert_ne!(en.pages[0].title, ours.pages[0].title, "{language}");
        }
    }
}
