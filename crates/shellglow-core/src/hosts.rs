// SPDX-License-Identifier: GPL-3.0-only
//! Hosts and groups: what a host inherits, what a search finds, and how a list is arranged.

use crate::model::{Group, Host, Id, Options};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

macro_rules! inherit {
    ($child:expr, $parent:expr, $($f:ident),*) => { $( if $child.$f.is_none() { $child.$f = $parent.$f.clone(); } )* };
}

/// Groups that can be looked up by id. A plain list looks through all of them each time; [`GroupTree`] doesn't.
pub trait Groups {
    fn group(&self, id: &str) -> Option<&Group>;
    /// What a host in this group gets from it and the groups around it.
    fn inherited(&self, id: &str) -> Cow<'_, Options> {
        Cow::Owned(handed_down(&ancestors(Some(id), self)))
    }
}
impl<T: AsRef<[Group]> + ?Sized> Groups for T {
    fn group(&self, id: &str) -> Option<&Group> {
        self.as_ref().iter().find(|g| g.id == id)
    }
}

/// All the groups with their places by id, for asking about many hosts: the work for a host doesn't grow with how
/// many groups there are, and what all hosts of a group share is worked out once.
#[derive(Clone, Debug, Default)]
pub struct GroupTree {
    groups: Vec<Group>,
    at: HashMap<Id, usize>,
    /// For each group, what its hosts inherit and its [`path`].
    shared: Vec<(Options, String)>,
}
impl GroupTree {
    pub fn new(groups: Vec<Group>) -> Self {
        let mut at = HashMap::with_capacity(groups.len());
        for (i, g) in groups.iter().enumerate() {
            // Of two with one id, the first, as looking through the list finds.
            at.entry(g.id.clone()).or_insert(i);
        }
        let mut tree = Self { groups, at, shared: Vec::new() };
        tree.shared = tree
            .groups
            .iter()
            .map(|g| {
                let around = ancestors(Some(&g.id), &tree);
                (handed_down(&around), joined(&around))
            })
            .collect();
        tree
    }
    fn shared(&self, id: &str) -> Option<&(Options, String)> {
        self.shared.get(*self.at.get(id)?)
    }
    /// The same as [`path`], without making it anew.
    pub fn path(&self, id: Option<&str>) -> &str {
        id.and_then(|id| self.shared(id)).map_or("", |(_, path)| path)
    }
    /// The user name in a host's [`effective`] settings, without making all of them.
    pub fn username<'a>(&'a self, host: &'a Host) -> Option<&'a str> {
        let own = host.options.username.as_deref();
        own.or_else(|| self.shared(host.group.as_deref()?)?.0.username.as_deref())
    }
    /// The groups, in the order given.
    pub fn list(&self) -> &[Group] {
        &self.groups
    }
    /// How many hosts are in each group and the groups inside it ([`hosts_in`] for all of them at once). A group
    /// without any isn't named.
    pub fn counts(&self, hosts: &[Host]) -> HashMap<Id, usize> {
        let mut own: HashMap<&str, usize> = HashMap::new();
        for id in hosts.iter().filter_map(|h| h.group.as_deref()) {
            *own.entry(id).or_default() += 1;
        }
        let mut all: HashMap<Id, usize> = HashMap::new();
        for (id, n) in own {
            for g in ancestors(Some(id), self) {
                *all.entry(g.id.clone()).or_default() += n;
            }
        }
        all
    }
}
impl Groups for GroupTree {
    fn group(&self, id: &str) -> Option<&Group> {
        self.groups.get(*self.at.get(id)?)
    }
    fn inherited(&self, id: &str) -> Cow<'_, Options> {
        self.shared(id).map(|(options, _)| Cow::Borrowed(options)).unwrap_or_default()
    }
}

/// A host's settings after its groups fill in what it leaves open. The nearest group wins.
pub fn effective(host: &Host, groups: &(impl Groups + ?Sized)) -> Options {
    let mut o = host.options.clone();
    if let Some(g) = host.group.as_deref() {
        fill(&mut o, &groups.inherited(g));
    }
    o.env = o.env.filter(|env| !env.is_empty());
    o
}

/// What work on a host started from: the server it reaches, and how it signs in there, with what its groups give
/// it. What the work finds out later (a sign-in to keep, that the server encrypts) belongs to the host only while
/// this still holds: a host edited meanwhile to reach another server, or to sign in another way, doesn't get it.
/// What else was edited meanwhile (its name, its group, how it looks) makes no difference.
#[derive(Clone, Debug)]
pub struct Basis {
    place: (crate::model::Protocol, String, u16, Option<String>, Vec<Id>, Option<crate::model::Proxy>),
    sign_in: (Option<String>, Option<crate::secret::SecretRef>),
    saved: bool,
}

impl Basis {
    /// `saved`: the host was saved when the work began, so once it is gone it was removed, and isn't made again.
    pub fn of(host: &Host, groups: &(impl Groups + ?Sized), saved: bool) -> Self {
        let o = effective(host, groups);
        let port = o.port.unwrap_or(host.protocol.default_port());
        let serial = host.serial.as_ref().map(|s| s.port.clone());
        let jump = o.jump.clone().unwrap_or_default();
        let user = o.username.clone().filter(|u| !u.is_empty());
        Self {
            place: (host.protocol, host.address.trim().to_lowercase(), port, serial, jump, o.proxy.clone()),
            sign_in: (user, o.password.clone()),
            saved,
        }
    }
    /// The host was saved when the work began.
    pub fn saved(&self) -> bool {
        self.saved
    }
    /// It still reaches the same server, the same way.
    pub fn same_server(&self, now: &Basis) -> bool {
        self.place == now.place
    }
    /// The same server, signing in as the same user with the same password.
    pub fn same_sign_in(&self, now: &Basis) -> bool {
        self.same_server(now) && self.sign_in == now.sign_in
    }
}

/// What these groups, nearest first, give to a host.
fn handed_down(groups: &[&Group]) -> Options {
    let mut o = Options::default();
    for g in groups {
        fill(&mut o, &g.options);
    }
    o
}

/// Fills in what is open in `o` from `p`.
fn fill(o: &mut Options, p: &Options) {
    // Settings from a key, password or identity belong together: one source only.
    let has_sign_in = o.identity.is_some() || o.password.is_some() || o.key.is_some();
    if !has_sign_in {
        inherit!(o, p, identity, password, key);
    }
    inherit!(
        o,
        p,
        port,
        username,
        jump,
        proxy,
        startup_snippet,
        startup_macro,
        command,
        keepalive_secs,
        compression,
        agent_auth,
        agent_forwarding,
        x11_forwarding,
        x11_untrusted,
        legacy_algorithms,
        post_quantum,
        monitoring,
        follow_folder,
        remote_folder,
        local_folder,
        theme,
        font_size,
        term,
        charset,
        backspace_is_ctrl_h,
        log_output,
        paste_delay_ms,
        highlight,
        reconnect,
        lock_title,
        read_only
    );
    if let Some(from) = p.env.as_ref().filter(|env| !env.is_empty()) {
        let env = o.env.get_or_insert_default();
        for (k, v) in from {
            env.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

/// A group and the groups around it, nearest first. A loop ends the list.
pub fn ancestors<'a>(id: Option<&str>, groups: &'a (impl Groups + ?Sized)) -> Vec<&'a Group> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut next = id.and_then(|id| groups.group(id));
    while let Some(g) = next.filter(|g| seen.insert(g.id.as_str())) {
        out.push(g);
        next = g.parent.as_deref().and_then(|id| groups.group(id));
    }
    out
}

/// The nearest of these groups that decides something a host leaves open: its name and what it says.
pub fn given<T>(
    group: Option<&str>,
    groups: &(impl Groups + ?Sized),
    field: impl Fn(&Options) -> Option<T>,
) -> Option<(String, T)> {
    ancestors(group, groups).into_iter().find_map(|g| Some((g.name.clone(), field(&g.options)?)))
}

/// "Company / Production / Web".
pub fn path(id: Option<&str>, groups: &(impl Groups + ?Sized)) -> String {
    joined(&ancestors(id, groups))
}
fn joined(groups: &[&Group]) -> String {
    groups.iter().rev().map(|g| g.name.as_str()).collect::<Vec<_>>().join(" / ")
}

/// Every host in a group and the groups inside it.
pub fn hosts_in<'a>(group: &str, hosts: &'a [Host], groups: &[Group]) -> Vec<&'a Host> {
    hosts.iter().filter(|h| ancestors(h.group.as_deref(), groups).iter().any(|g| g.id == group)).collect()
}

/// Whether moving `group` into `parent` would put it inside itself.
pub fn would_loop(group: &str, parent: Option<&str>, groups: &[Group]) -> bool {
    ancestors(parent, groups).iter().any(|g| g.id == group)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrange {
    #[default]
    Name,
    Recent,
    Address,
}

#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub text: String,
    /// All of these must be on the host.
    pub tags: Vec<String>,
    /// Only what is directly in this group (everything below it while searching); `None` is the top level,
    /// which lists every host.
    pub group: Option<Id>,
    pub arrange: Arrange,
    /// "Hide grouped": only what is directly in `group` (at the top level, only hosts in no group), also while
    /// searching or filtering by tag. A grouped host then shows only inside its group. A host whose group no
    /// longer exists is in no group.
    pub hide_grouped: bool,
}

/// The hosts to show.
pub fn find<'a>(filter: &Filter, hosts: &'a [Host], groups: &(impl Groups + ?Sized)) -> Vec<&'a Host> {
    let words: Vec<String> = filter.text.to_lowercase().split_whitespace().map(str::to_string).collect();
    let searching = !words.is_empty() || !filter.tags.is_empty();
    let mut v: Vec<&Host> = hosts
        .iter()
        .filter(|h| {
            // A group that no longer exists is no group.
            let own = || h.group.as_deref().filter(|g| groups.group(g).is_some());
            let inside = match (filter.group.as_deref(), searching) {
                (g, _) if filter.hide_grouped => own() == g,
                // Hide grouped off: the top level lists every host, grouped ones too.
                (None, _) => true,
                (Some(g), true) => ancestors(own(), groups).iter().any(|x| x.id == g),
                (Some(g), false) => own() == Some(g),
            };
            inside && filter.tags.iter().all(|t| h.tags.contains(t)) && says(h, &words)
        })
        .collect();
    // Cached: the names are put in lower case once each, not at every comparison.
    match filter.arrange {
        Arrange::Name => v.sort_by_cached_key(|h| (!h.favorite, h.label.to_lowercase())),
        Arrange::Recent => v.sort_by_cached_key(|h| (std::cmp::Reverse(h.last_used), h.label.to_lowercase())),
        Arrange::Address => v.sort_by_cached_key(|h| (address_key(&h.address), h.label.to_lowercase())),
    }
    v
}

/// Whether all the words, in lower case, are in what a host says about itself.
fn says(h: &Host, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let user = h.options.username.as_deref().unwrap_or("");
    let tags = h.tags.join(" ");
    let alias = |key: &str| h.extra.get(key).map_or("", String::as_str);
    let text = format!(
        "{} {} {user} {tags} {} {} {} {}",
        h.label,
        h.address,
        h.notes,
        h.protocol.id(),
        alias(crate::import::ALIASES),
        alias(crate::openssh::source::FROM_NAME)
    )
    .to_lowercase();
    words.iter().all(|w| text.contains(w))
}

/// Sorts 10.0.0.9 before 10.0.0.10.
fn address_key(a: &str) -> (u8, u128, String) {
    match a.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v)) => (0, u128::from(u32::from(v)), String::new()),
        Ok(std::net::IpAddr::V6(v)) => (1, u128::from(v), String::new()),
        Err(_) => (2, 0, a.to_lowercase()),
    }
}

/// Every tag in use, with how many hosts have it.
pub fn tags(hosts: &[Host]) -> Vec<(String, usize)> {
    let mut m: BTreeMap<String, usize> = BTreeMap::new();
    for t in hosts.iter().flat_map(|h| &h.tags) {
        *m.entry(t.clone()).or_default() += 1;
    }
    m.into_iter().collect()
}

/// Whether text is a plain host name or address. Host names reach other programs, some through a shell, so
/// nothing that means something to one is allowed.
pub fn is_host_name(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_alphanumeric() || ".-_:[]%".contains(c))
}
/// The same for a user name. `DOMAIN\name`, `name@domain` and spaces inside are real ones.
pub fn is_user_name(s: &str) -> bool {
    !s.starts_with('-') && s.chars().all(|c| c.is_alphanumeric() || ".-_@\\+$ ".contains(c))
}

/// What is wrong with a host as typed: field name and reason. Empty when it can be saved.
pub fn validate(h: &Host) -> Vec<(&'static str, &'static str)> {
    use crate::model::Protocol as P;
    let mut out = Vec::new();
    let needs_address =
        !matches!(h.protocol, P::Serial | P::Shell | P::Wsl | P::S3 | P::AzureBlob | P::Gcs | P::Xdmcp);
    let a = h.address.trim();
    if needs_address && a.is_empty() {
        out.push(("address", "needed"));
    }
    let free =
        matches!(h.protocol, P::File | P::Shell | P::Browser | P::S3 | P::WebDav | P::AzureBlob | P::Gcs);
    let plain = if free {
        !a.starts_with('-') && !a.chars().any(char::is_control)
    } else {
        a.is_empty()
            || is_host_name(a)
            || matches!(h.protocol, P::Wsl | P::Serial | P::Xdmcp)
                && !a.starts_with('-')
                && !a.contains(char::is_whitespace)
    };
    if !plain {
        out.push(("address", "not_an_address"));
    }
    if h.options.port == Some(0) {
        out.push(("port", "out_of_range"));
    }
    if h.options.username.as_deref().is_some_and(|u| u.contains(char::is_whitespace) || !is_user_name(u)) {
        out.push(("username", "has_spaces"));
    }
    out
}

/// What Shellglow runs to learn a server's system: the kernel's name (`uname -a`), then `/etc/os-release`, which
/// names it more closely. Nothing in it changes the server, in any shell: no redirection (`2>/dev/null` would
/// make a file `\dev\null` in a Windows shell) and `;`, which PowerShell takes too. What a shell that knows
/// neither says on its error output is read as well ([`detect_os_output`]).
pub const OS_PROBE: &str = "uname -a; cat /etc/os-release";

/// The system a host runs, from what [`OS_PROBE`] printed and what it wrote as errors. A Windows server's own
/// shell (`cmd` or PowerShell) knows neither `cat` nor `uname`, and says so on its error output.
pub fn detect_os_output(stdout: &str, stderr: &str) -> String {
    let found = detect_os(stdout);
    if !found.is_empty() {
        return found;
    }
    let e = stderr.to_lowercase();
    let windows = [
        // cmd and PowerShell, for a command they don't know.
        "is not recognized as an internal or external command",
        "is not recognized as the name of a cmdlet",
        "is not recognized as a name of a cmdlet",
        "commandnotfoundexception",
        // Windows PowerShell 5 doesn't know `||`.
        "is not a valid statement separator",
        "microsoft windows",
    ];
    if windows.iter().any(|w| e.contains(w)) {
        return "windows".into();
    }
    String::new()
}

/// The system a host runs, from the text of `/etc/os-release` or `uname`.
pub fn detect_os(text: &str) -> String {
    let id =
        text.lines().find_map(|l| l.strip_prefix("ID=")).map(|v| v.trim_matches(['"', '\'']).to_lowercase());
    if let Some(id) = id {
        // It comes from the server, and goes on to other programs.
        let plain = id.len() <= 32 && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        return if plain { id } else { String::new() };
    }
    // `uname -a`'s first word is the kernel's name; the rest (the host's own name among it) says nothing. What the
    // server prints as it starts (a greeting, the last sign-in) may come before it: each line's first word is
    // looked at, in order.
    let kernels = [
        ("darwin", "macos"),
        ("freebsd", "freebsd"),
        ("openbsd", "openbsd"),
        ("netbsd", "netbsd"),
        // busybox-w32 and other ports.
        ("windows_nt", "windows"),
        // Git for Windows, MSYS2 and Cygwin shells on a Windows server.
        ("mingw", "windows"),
        ("msys", "windows"),
        ("cygwin", "windows"),
        ("linux", "linux"),
    ];
    for line in text.lines() {
        let first = line.split_whitespace().next().unwrap_or_default().to_lowercase();
        if let Some((_, os)) = kernels.iter().find(|(start, _)| first.starts_with(start)) {
            return (*os).into();
        }
    }
    if cisco(text) {
        return "cisco".into();
    }
    String::new()
}

/// Whether a network device that knows no kernel's name answered as Cisco's: in the words of its systems (`Cisco
/// IOS`, `IOS-XE`, `NX-OS`) or with `Cisco` as a word of its own (`by Cisco Systems, Inc.`), never as part of a
/// name such as a host's (`cisco-gw`, `cisco1#`).
fn cisco(text: &str) -> bool {
    let t = text.to_lowercase();
    ["cisco ios", "ios-xe", "ios xe", "nx-os", "cisco nexus", "cisco adaptive security appliance"]
        .iter()
        .any(|m| t.contains(m))
        || t.split_whitespace().any(|w| w.trim_matches([',', '.', ';', ':', '(', ')', '"', '\'']) == "cisco")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::SecretRef;
    fn g(id: &str, parent: Option<&str>, o: Options) -> Group {
        Group { id: id.into(), name: id.to_uppercase(), parent: parent.map(Into::into), options: o }
    }
    fn h(label: &str, group: Option<&str>) -> Host {
        Host {
            id: label.into(),
            label: label.into(),
            address: label.into(),
            group: group.map(Into::into),
            ..Default::default()
        }
    }
    #[test]
    fn what_a_host_leaves_open_is_traced_to_the_nearest_group_that_decides_it() {
        let size = |n| Options { font_size: Some(n), ..Options::default() };
        let mut top = size(20);
        top.lock_title = Some(true);
        let groups =
            [g("top", None, top), g("mid", Some("top"), size(14)), g("low", Some("mid"), <_>::default())];
        let from = |group| given(group, &groups[..], |o| o.font_size);
        assert_eq!(from(Some("low")), Some(("MID".into(), 14)));
        assert_eq!(from(Some("top")), Some(("TOP".into(), 20)));
        assert_eq!(from(None), None);
        assert_eq!(given(Some("low"), &groups[..], |o| o.lock_title), Some(("TOP".into(), true)));
        assert_eq!(given(Some("low"), &groups[..], |o| o.charset.clone()), None);
    }
    #[test]
    fn the_nearest_group_wins_and_sign_in_stays_together() {
        let top = Options {
            port: Some(2222),
            username: Some("top".into()),
            env: Some([("A".into(), "1".into()), ("B".into(), "1".into())].into()),
            ..Default::default()
        };
        let sub = Options {
            username: Some("sub".into()),
            key: Some("k".into()),
            env: Some([("B".into(), "2".into())].into()),
            ..Default::default()
        };
        let groups = [g("top", None, top), g("sub", Some("top"), sub)];
        let mut x = h("web", Some("sub"));
        let e = effective(&x, &groups);
        assert_eq!((e.port, e.username.as_deref(), e.key.as_deref()), (Some(2222), Some("sub"), Some("k")));
        let env = e.env.unwrap();
        assert_eq!((env.get("A").unwrap().as_str(), env.get("B").unwrap().as_str()), ("1", "2"));
        x.options.password = Some(SecretRef::Vault("p".into()));
        assert_eq!(effective(&x, &groups).key, None);
        assert_eq!(path(Some("sub"), &groups), "TOP / SUB");
    }
    #[test]
    fn loops_in_groups_end() {
        let groups = [g("a", Some("b"), Options::default()), g("b", Some("a"), Options::default())];
        assert_eq!(ancestors(Some("a"), &groups).len(), 2);
        assert!(would_loop("a", Some("b"), &groups));
        assert!(!would_loop("a", None, &groups));
    }
    #[test]
    fn counting_all_groups_at_once_agrees_with_counting_each() {
        let o = Options::default;
        // Nested, beside, empty, a loop (x and y), one whose parent is gone, and an id used twice.
        let groups = vec![
            g("a", None, o()),
            g("b", Some("a"), o()),
            g("c", Some("b"), o()),
            g("empty", Some("a"), o()),
            g("x", Some("y"), o()),
            g("y", Some("x"), o()),
            g("orphan", Some("gone"), o()),
            g("b", None, o()),
        ];
        let hosts: Vec<Host> = [
            None,
            Some("a"),
            Some("b"),
            Some("b"),
            Some("c"),
            Some("x"),
            Some("y"),
            Some("y"),
            Some("orphan"),
            Some("gone"),
        ]
        .iter()
        .enumerate()
        .map(|(i, at)| h(&format!("h{i}"), *at))
        .collect();
        let tree = GroupTree::new(groups.clone());
        let counts = tree.counts(&hosts);
        for g in &groups {
            let n = counts.get(&g.id).copied().unwrap_or_default();
            assert_eq!(n, hosts_in(&g.id, &hosts, &groups).len(), "{}", g.id);
        }
        assert_eq!(counts.get("a"), Some(&4));
        assert!(!counts.contains_key("empty") && !counts.contains_key("gone"));
        for x in &hosts {
            assert_eq!(path(x.group.as_deref(), &tree), path(x.group.as_deref(), &groups));
            assert_eq!(effective(x, &tree), effective(x, &groups));
        }
    }
    #[test]
    fn what_a_group_shares_is_what_each_host_would_find() {
        let env = |k: &str, v: &str| Some([(k.to_string(), v.to_string())].into());
        let top = Options {
            port: Some(2222),
            username: Some("top".into()),
            password: Some(SecretRef::Vault("p".into())),
            env: env("A", "top"),
            ..Default::default()
        };
        let sub = Options { key: Some("k".into()), env: env("A", "sub"), ..Default::default() };
        let groups =
            vec![g("top", None, top), g("mid", Some("top"), Options::default()), g("sub", Some("mid"), sub)];
        let tree = GroupTree::new(groups.clone());
        let mut own = h("own", Some("sub"));
        own.options.username = Some("me".into());
        own.options.env = env("B", "own");
        let hosts =
            [h("web", Some("sub")), own, h("mid", Some("mid")), h("none", None), h("gone", Some("gone"))];
        for x in &hosts {
            let e = effective(x, &tree);
            assert_eq!(e, effective(x, &groups), "{}", x.label);
            assert_eq!(tree.username(x), e.username.as_deref(), "{}", x.label);
            assert_eq!(tree.path(x.group.as_deref()), path(x.group.as_deref(), &groups), "{}", x.label);
        }
        let web = effective(&hosts[0], &tree);
        // The key is nearer, so the password further out is not taken with it.
        assert_eq!((web.port, web.key.as_deref(), web.password), (Some(2222), Some("k"), None));
        assert_eq!(web.env, env("A", "sub"));
        assert_eq!(tree.username(&hosts[1]), Some("me"));
        assert_eq!(effective(&hosts[1], &tree).env.unwrap().len(), 2);
        assert_eq!(tree.path(Some("sub")), "TOP / MID / SUB");
    }
    #[test]
    fn searching_looks_everywhere_below() {
        let groups = [g("a", None, Options::default()), g("b", Some("a"), Options::default())];
        let mut hosts = vec![h("web", Some("b")), h("db", None), h("cache", Some("a"))];
        hosts.first_mut().unwrap().tags = vec!["prod".into(), "eu".into()];
        let f = |text: &str, tags: &[&str], group: Option<&str>| {
            let f = Filter {
                text: text.into(),
                tags: tags.iter().map(|s| (*s).to_string()).collect(),
                group: group.map(Into::into),
                ..Default::default()
            };
            find(&f, &hosts, &groups).into_iter().map(|h| h.label.clone()).collect::<Vec<_>>()
        };
        assert_eq!(f("", &[], None), ["cache", "db", "web"], "Hide grouped off: every host at the top level");
        assert_eq!(f("", &[], Some("a")), ["cache"]);
        assert_eq!(f("WEB eu", &[], Some("a")), ["web"]);
        assert_eq!(f("", &["prod", "eu"], None), ["web"]);
        assert!(f("", &["prod", "us"], None).is_empty());
        assert_eq!(hosts_in("a", &hosts, &groups).len(), 2);
        assert_eq!(tags(&hosts), [("eu".to_string(), 1), ("prod".to_string(), 1)]);
    }
    #[test]
    fn hide_grouped_keeps_grouped_hosts_inside_their_group_even_while_searching() {
        // only hosts in no group under Hosts; a grouped one only inside its group.
        let groups = [g("a", None, Options::default()), g("b", Some("a"), Options::default())];
        let mut hosts = vec![h("web", Some("b")), h("db", None), h("cache", Some("a"))];
        for x in &mut hosts {
            x.tags = vec!["prod".into()];
        }
        let f = |text: &str, tags: &[&str], group: Option<&str>| {
            let f = Filter {
                text: text.into(),
                tags: tags.iter().map(|s| (*s).to_string()).collect(),
                group: group.map(Into::into),
                hide_grouped: true,
                ..Default::default()
            };
            find(&f, &hosts, &groups).into_iter().map(|h| h.label.clone()).collect::<Vec<_>>()
        };
        assert_eq!(f("", &[], None), ["db"]);
        assert_eq!(f("ssh", &[], None), ["db"], "web and cache are in groups");
        assert_eq!(f("", &["prod"], None), ["db"]);
        assert_eq!(f("", &["prod"], Some("a")), ["cache"], "web is in a, but inside b");
        assert_eq!(f("web", &[], Some("b")), ["web"]);
    }
    #[test]
    fn a_group_that_is_gone_is_no_group() {
        let groups = [g("a", None, Options::default())];
        let hosts = vec![h("web", Some("gone")), h("db", Some("a"))];
        let f = |group: Option<&str>, hide_grouped: bool| {
            let f = Filter { group: group.map(Into::into), hide_grouped, ..Default::default() };
            find(&f, &hosts, &groups).into_iter().map(|h| h.label.clone()).collect::<Vec<_>>()
        };
        assert_eq!(f(None, false), ["db", "web"]);
        assert_eq!(f(None, true), ["web"], "web's group is gone, so it is in none");
        assert_eq!(f(Some("a"), true), ["db"]);
        assert!(f(Some("gone"), false).is_empty());
    }
    #[test]
    fn lists_are_arranged() {
        let mut v = vec![h("10.0.0.10", None), h("10.0.0.9", None)];
        v.first_mut().unwrap().last_used = 5;
        let by =
            |a| find(&Filter { arrange: a, ..Default::default() }, &v, &[]).first().unwrap().label.clone();
        assert_eq!(by(Arrange::Address), "10.0.0.9");
        assert_eq!(by(Arrange::Recent), "10.0.0.10");
    }
    #[test]
    fn mistakes_are_named() {
        assert_eq!(validate(&Host::default()), [("address", "needed")]);
        let mut x = h("-oProxyCommand", None);
        assert_eq!(validate(&x), [("address", "not_an_address")]);
        x = h("web", None);
        assert!(validate(&x).is_empty());
        x.options.port = Some(0);
        assert_eq!(validate(&x), [("port", "out_of_range")]);
    }
    #[test]
    fn systems_are_recognised() {
        assert_eq!(detect_os("NAME=x\nID=\"rocky\"\n"), "rocky");
        assert_eq!(detect_os("Darwin mac 23"), "macos");
        assert_eq!(detect_os("?"), "");
    }
    #[test]
    fn windows_is_recognised_from_its_error_output() {
        // What each shell printed for the probe, recorded from Windows OpenSSH.
        let cmd_err = "The system cannot find the path specified.\r\n'uname' is not recognized as an internal or \
                       external command,\r\noperable program or batch file.\r\n";
        assert_eq!(
            detect_os_output("\r\nMicrosoft Windows [Version 10.0.20348.2700]\r\n", cmd_err),
            "windows"
        );
        assert_eq!(detect_os_output("", cmd_err), "windows");
        let ps5 = "At line:1 char:33\r\n+ cat /etc/os-release 2>/dev/null || uname -a || ver\r\n+ \
                   ~~\r\nThe token '||' is not a valid statement separator in this version.";
        assert_eq!(detect_os_output("", ps5), "windows");
        let ps7 = "uname: The term 'uname' is not recognized as a name of a cmdlet, function, script file, or \
                   executable program.";
        assert_eq!(detect_os_output("", ps7), "windows");
        let ps = "+ CategoryInfo : ObjectNotFound: (uname:String) [], CommandNotFoundException";
        assert_eq!(detect_os_output("", ps), "windows");
        // A POSIX server answers on its output; its errors say nothing about Windows.
        assert_eq!(detect_os_output("ID=debian\n", "ver: not found"), "debian");
        assert_eq!(detect_os_output("", "sh: 1: ver: not found\n"), "");
    }
    #[test]
    fn the_probe_is_harmless_in_every_shell() {
        // `2>/dev/null` would make a file `\dev\null` in a Windows shell; `||` is no separator in PowerShell 5.
        assert!(!OS_PROBE.contains("/dev/null") && !OS_PROBE.contains("||") && !OS_PROBE.contains('>'));
        assert_eq!(OS_PROBE, "uname -a; cat /etc/os-release");
        // A POSIX server: the kernel's line, then its release, which names it more closely.
        assert_eq!(detect_os_output("Linux web 6.1.0 #1 SMP x86_64 GNU/Linux\nID=debian\n", ""), "debian");
        assert_eq!(
            detect_os_output("FreeBSD box 14.0-RELEASE amd64\n", "cat: /etc/os-release: No such file"),
            "freebsd"
        );
    }
    #[test]
    fn the_system_is_the_kernel_s_name_not_a_host_s() {
        for (uname, os) in [
            ("Linux windows-build 6.1.0 #1 SMP x86_64 GNU/Linux", "linux"),
            ("Darwin windows-mac 23.1.0 Darwin Kernel", "macos"),
            ("Linux cisco-gw 5.10 x86_64", "linux"),
            ("MINGW64_NT-10.0-20348 box 3.4.10.x86_64 2024-02-10 x86_64 Msys", "windows"),
            ("MSYS_NT-10.0-22631 box 3.5.4 x86_64 Msys", "windows"),
            ("CYGWIN_NT-10.0-19045 box 3.5.3-1.x86_64 x86_64 Cygwin", "windows"),
            ("FreeBSD linux-box 14.0-RELEASE amd64", "freebsd"),
            ("OpenBSD darwin 7.4 GENERIC#1 amd64", "openbsd"),
        ] {
            assert_eq!(detect_os(uname), os, "{uname}");
            assert_eq!(detect_os(&format!("\n{uname}\n")), os, "{uname}");
        }
        // A network device answers with its own words.
        assert_eq!(detect_os("% Invalid input detected at '^' marker.\nCisco IOS Software"), "cisco");
    }
    #[test]
    fn what_a_server_prints_as_it_starts_doesn_t_hide_its_kernel() {
        for (out, os) in [
            (
                "Welcome to web-1\nLast login: Mon Dec  7 10:00 from 10.0.0.2\nLinux web-1 6.1.0 x86_64",
                "linux",
            ),
            ("\n  \nhello there\nFreeBSD box 14.0-RELEASE amd64\n", "freebsd"),
            ("Welcome to cisco-lab\nLinux cisco 5.10 x86_64", "linux"),
            ("Have a nice day\nDarwin mac 23.1.0", "macos"),
            ("Windows_NT box 10.0 19045 x86_64", "windows"),
            // The word Windows in a greeting is no kernel's name.
            ("Windows users: see the wiki\nLinux web 6.1.0", "linux"),
        ] {
            assert_eq!(detect_os(out), os, "{out}");
        }
    }
    #[test]
    fn cisco_is_known_by_its_own_words_never_by_a_host_s_name() {
        for out in [
            "% Invalid input detected at '^' marker.\nCisco IOS Software, C2960 Software",
            "Cisco IOS XE Software, Version 17.03.04a",
            "IOS-XE Software",
            "Cisco Nexus Operating System (NX-OS) Software",
            "Copyright (c) 1986-2023 by Cisco Systems, Inc.",
            "% Invalid command at '^' marker.\nCISCO",
        ] {
            assert_eq!(detect_os(out), "cisco", "{out}");
        }
        for out in [
            "SunOS cisco-gw 5.11 i86pc",
            "cisco-gw#",
            "cisco1> uname\n% Unknown command",
            "Welcome to cisco-lab.example.com",
            "AIX ciscobox 3 7",
        ] {
            assert_eq!(detect_os(out), "", "{out}");
        }
    }
}
