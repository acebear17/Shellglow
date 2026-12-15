// SPDX-License-Identifier: GPL-3.0-only
//! Adding imported things to what a person already has, without doubles.

use super::{HIDDEN, Imported, is_hidden};
use crate::export::{Bundle, Lookup};
use crate::model::{
    Forward, Group, Host, Id, Identity, Key, KnownHost, Macro, MacroStep, Options, Protocol, Snippet, new_id,
};
use crate::openssh::{directives, lexer};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedHost {
    pub id: Id,
    pub label: String,
}

/// What [`merge`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    pub added: Vec<MergedHost>,
    /// Hosts that were there already and gained something they lacked.
    pub updated: Vec<MergedHost>,
    /// Hosts that were there already, with nothing to add.
    pub skipped: Vec<MergedHost>,
    /// Other things added: groups, keys, sign-ins, snippets, forwards, macros and known hosts.
    pub others_added: usize,
    pub warnings: Vec<String>,
}

type Place = (Protocol, String, u16, String);

/// Two hosts with the same place are the same host.
fn place(look: &Lookup<'_>, host: &Host) -> Place {
    let o = look.effective_options(host);
    let address = match &host.serial {
        Some(s) if host.protocol == Protocol::Serial && !s.port.is_empty() => &s.port,
        _ if host.address.is_empty() => &host.label,
        _ => &host.address,
    };
    let port = o.port.unwrap_or(host.protocol.default_port());
    (host.protocol, address.to_lowercase(), port, o.username.unwrap_or_default())
}

/// From the ids in the file to the ids things have now. A file only reaches what it brought: a reference to
/// anything else is dropped, so naming one of the person's own ids gets a file nothing of theirs.
#[derive(Default)]
struct Ids(HashMap<Id, Id>);

impl Ids {
    /// The id now, or false when the file never brought it.
    fn swap(&self, id: &mut Id) -> bool {
        self.0.get(id).map(|new| new.clone_into(id)).is_some()
    }

    fn swap_some(&self, id: &mut Option<Id>) {
        *id = id.take().and_then(|old| self.0.get(&old).cloned());
    }

    fn swap_all(&self, list: &mut Vec<Id>) {
        let mut seen = HashSet::new();
        list.retain_mut(|id| self.swap(id) && seen.insert(id.clone()));
    }

    fn options(&self, o: &mut Options) {
        for id in [&mut o.identity, &mut o.key, &mut o.startup_snippet, &mut o.startup_macro] {
            self.swap_some(id);
        }
        if let Some(jump) = &mut o.jump {
            self.swap_all(jump);
        }
        if o.jump.as_ref().is_some_and(Vec::is_empty) {
            o.jump = None;
        }
    }
}

fn fresh(id: &Id, taken: bool) -> Id {
    if taken || id.is_empty() { new_id() } else { id.clone() }
}

/// Add each thing from the file that is not there yet, and note which id it ended up with. `$keys` names a
/// thing in ways that make two of them the same: sharing any one is enough, and the first one there wins.
macro_rules! add {
    ($existing:expr, $incoming:expr, $ids:expr, $report:expr, $keys:expr) => {{
        let keys = $keys;
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut taken: HashSet<Id> = HashSet::new();
        for (at, x) in $existing.iter().enumerate() {
            taken.insert(x.id.clone());
            for k in keys(x) {
                index.entry(k).or_insert(at);
            }
        }
        let mut added: HashSet<Id> = HashSet::new();
        for mut item in std::mem::take(&mut $incoming) {
            let old = item.id.clone();
            let at = keys(&item).into_iter().filter_map(|k| index.get(&k).copied()).min();
            let id = match at.and_then(|at| $existing.get(at)) {
                Some(x) => x.id.clone(),
                None => {
                    item.id = fresh(&old, taken.contains(&old));
                    let id = item.id.clone();
                    taken.insert(id.clone());
                    for k in keys(&item) {
                        index.entry(k).or_insert($existing.len());
                    }
                    added.insert(id.clone());
                    $existing.push(item);
                    $report.others_added += 1;
                    id
                }
            };
            $ids.0.insert(old, id);
        }
        added
    }};
}

/// For each host, whether it asks for untrusted X11 once its folders fill in what it leaves open, as
/// [`crate::hosts::effective`] would say: the host's own answer first, then the nearest folder that has one. A
/// loop of folders, or one that isn't in the file, ends the search. Each folder is looked up once, however deep
/// the file's folders go.
fn untrusted_x11(hosts: &[Host], groups: &[Group]) -> Vec<bool> {
    // The first folder of an id is the one a search by id finds.
    let mut by_id: HashMap<&str, &Group> = HashMap::new();
    for g in groups {
        by_id.entry(g.id.as_str()).or_insert(g);
    }
    // What a folder passes down, worked out once for each.
    let mut passed: HashMap<&str, Option<bool>> = HashMap::new();
    hosts
        .iter()
        .map(|h| {
            if let Some(own) = h.options.x11_untrusted {
                return own;
            }
            let mut walked: Vec<&str> = Vec::new();
            let mut seen: HashSet<&str> = HashSet::new();
            let mut next = h.group.as_deref();
            let mut found = None;
            while let Some(id) = next {
                if let Some(known) = passed.get(id) {
                    found = *known;
                    break;
                }
                if !seen.insert(id) {
                    break;
                }
                let Some(g) = by_id.get(id) else { break };
                walked.push(id);
                if g.options.x11_untrusted.is_some() {
                    found = g.options.x11_untrusted;
                    break;
                }
                next = g.parent.as_deref();
            }
            for id in walked {
                passed.insert(id, found);
            }
            found == Some(true)
        })
        .collect()
}

/// Put imported things into `existing`. A host that is already there (same protocol, address, port and
/// user) only gains settings it lacks; nothing a person chose is overwritten.
pub fn merge(existing: &mut Bundle, imported: Imported) -> MergeReport {
    merge_mapped(existing, imported, HashMap::new())
}

/// Only a reviewed source refresh supplies matches. Never trust ids sent by an import file.
pub(crate) fn merge_mapped(
    existing: &mut Bundle,
    mut imported: Imported,
    matches: HashMap<Id, Id>,
) -> MergeReport {
    let mut report =
        MergeReport { warnings: std::mem::take(&mut imported.warnings), ..MergeReport::default() };
    let mut ids = Ids(matches);
    let places = imported_places(&imported);

    // What signs in by itself here must not do so for hosts someone else chose.
    let guarded = Guarded {
        groups: existing.groups.iter().filter(|g| signs_in(&g.options)).map(|g| g.id.clone()).collect(),
        identities: existing
            .identities
            .iter()
            .filter(|i| i.password.is_some())
            .map(|i| i.id.clone())
            .collect(),
        mine: existing.groups.iter().map(|g| g.id.clone()).collect(),
    };
    // A folder of the file that is merged into one of the person's own leaves its settings behind: what it asked
    // of its hosts, untrusted X11, goes with each new host instead.
    let restricted = untrusted_x11(&imported.hosts, &imported.groups);
    let groups = merge_groups(existing, std::mem::take(&mut imported.groups), &mut ids, &mut report);
    add!(existing.keys, imported.keys, ids, report, |k: &Key| {
        let mut ways = vec![format!("{:?}", ("id", &k.id, &k.label))];
        if !k.public.is_empty() {
            ways.push(format!("{:?}", ("public", &k.public)));
        }
        if k.path.is_some() {
            ways.push(format!("{:?}", ("path", &k.path, &k.certificate)));
        }
        ways
    });
    imported.identities.iter_mut().for_each(|i| ids.swap_some(&mut i.key));
    add!(existing.identities, imported.identities, ids, report, |i: &Identity| {
        [format!("{:?}", (&i.label, &i.username))]
    });
    let macros = add!(existing.macros, imported.macros, ids, report, |m: &Macro| [format!(
        "{:?}",
        (&m.label, &m.steps)
    )]);
    let snippets = add!(existing.snippets, imported.snippets, ids, report, |s: &Snippet| {
        [format!("{:?}", (&s.label, &s.script))]
    });
    let hosts = std::mem::take(&mut imported.hosts);
    merge_hosts(existing, hosts, &places, &mut ids, &guarded, &mut report, &restricted);

    // Everything has its final id now, so what is new can point at it.
    for group in existing.groups.iter_mut().filter(|g| groups.contains(&g.id)) {
        ids.options(&mut group.options);
        guarded.options(&group.name, &mut group.options, &mut report);
    }
    for snippet in existing.snippets.iter_mut().filter(|s| snippets.contains(&s.id)) {
        ids.swap_all(&mut snippet.targets);
    }
    for m in existing.macros.iter_mut().filter(|m| macros.contains(&m.id)) {
        m.steps.retain_mut(|step| match step {
            MacroStep::Run { macro_id } => ids.swap(macro_id),
            _ => true,
        });
    }
    imported.forwards.retain_mut(|f| {
        // Someone else's file never opens a connection by itself.
        f.auto_start = false;
        ids.swap(&mut f.host)
    });
    add!(existing.forwards, imported.forwards, ids, report, |f: &Forward| {
        [format!("{:?}", (f.kind, &f.host, &f.bind_address, f.bind_port, &f.target_host, f.target_port))]
    });
    merge_known_hosts(existing, &mut imported, &mut ids, &mut report);
    report
}

/// Groups and sign-ins of the person that hold a password, or a way to one.
struct Guarded {
    groups: HashSet<Id>,
    identities: HashSet<Id>,
    /// Every group the person had before.
    mine: HashSet<Id>,
}

impl Guarded {
    fn options(&self, label: &str, o: &mut Options, report: &mut MergeReport) {
        if o.identity.take_if(|i| self.identities.contains(i)).is_some() {
            report.warnings.push(format!("{label}: choose its sign-in yourself; yours wasn't given to it."));
        }
    }
    /// Whether a group, or one it is in, signs in by itself. `parents` holds each group's parent.
    fn group(&self, parents: &HashMap<&Id, Option<&Id>>, id: &Id) -> bool {
        let mut next = Some(id);
        for _ in 0..parents.len() + 1 {
            let Some(id) = next else { return false };
            if self.groups.contains(id) {
                return true;
            }
            next = parents.get(id).copied().flatten();
        }
        true
    }
}

/// What a folder of the person's would hand a host that neither the host nor the file's own folders set.
struct Lent {
    /// The nearest folder of the person's above it.
    folder: String,
    /// A command, something typed at the start, settings sent to the server, or hosts to go through.
    runs: bool,
    agent: bool,
    x11: bool,
}

/// What the person's folders above `group` would lend a host with these `options`: None when it is in none of
/// them, or they lend nothing of the kind. The file's own folders are always below the person's, never above:
/// a group of the person's only ever has another of theirs as its parent.
fn lent(
    options: &Options,
    group: Option<&Id>,
    groups: &HashMap<&Id, &Group>,
    mine: &HashSet<Id>,
) -> Option<Lent> {
    // Only what is looked at here, inherited as `hosts::effective` does: the nearest folder wins.
    let mut o = Options {
        command: options.command.clone(),
        startup_snippet: options.startup_snippet.clone(),
        startup_macro: options.startup_macro.clone(),
        jump: options.jump.clone(),
        agent_forwarding: options.agent_forwarding,
        x11_forwarding: options.x11_forwarding,
        ..Options::default()
    };
    let mut out: Option<Lent> = None;
    let mut seen = HashSet::new();
    let mut next = group;
    while let Some(g) = next.and_then(|id| groups.get(id)) {
        if !seen.insert(&g.id) {
            break;
        }
        next = g.parent.as_ref();
        let p = &g.options;
        if mine.contains(&g.id) {
            let l = out.get_or_insert_with(|| Lent {
                folder: g.name.clone(),
                runs: false,
                agent: false,
                x11: false,
            });
            l.runs |= (o.command.is_none() && p.command.as_deref().is_some_and(|c| !c.trim().is_empty()))
                || (o.startup_snippet.is_none() && p.startup_snippet.is_some())
                || (o.startup_macro.is_none() && p.startup_macro.is_some())
                || (o.jump.is_none() && p.jump.as_ref().is_some_and(|j| !j.is_empty()))
                // Settings sent to the server add up, one by one, from every folder.
                || p.env.as_ref().is_some_and(|e| !e.is_empty());
            l.agent |= o.agent_forwarding.is_none() && p.agent_forwarding == Some(true);
            l.x11 |= o.x11_forwarding.is_none() && p.x11_forwarding == Some(true);
        }
        macro_rules! inherit {
            ($($f:ident),*) => {$( if o.$f.is_none() { o.$f.clone_from(&p.$f); } )*};
        }
        inherit!(command, startup_snippet, startup_macro, jump, agent_forwarding, x11_forwarding);
    }
    out.filter(|l| l.runs || l.agent || l.x11)
}

fn signs_in(o: &Options) -> bool {
    has_sign_in(o) || o.proxy.is_some()
}

/// Whether a host has its own way to sign in already.
fn has_sign_in(o: &Options) -> bool {
    o.identity.is_some() || o.key.is_some() || o.password.is_some()
}

fn merge_known_hosts(
    existing: &mut Bundle,
    imported: &mut Imported,
    ids: &mut Ids,
    report: &mut MergeReport,
) {
    let trusted = existing.known_hosts.clone();
    // A file must never replace a key a person already trusts.
    imported.known_hosts.retain(|b| {
        // Nor add one of another kind beside it: that would be a second way in.
        let mut known = trusted.iter().filter(|a| a.host == b.host).peekable();
        let clash = known.peek().is_some() && known.all(|a| a.key != b.key);
        if clash {
            report.warnings.push(format!("{}: the file has a different server key; yours was kept.", b.host));
        }
        !clash
    });
    add!(existing.known_hosts, imported.known_hosts, ids, report, |k: &KnownHost| {
        [format!("{:?}", (&k.host, &k.algorithm, &k.key))]
    });
}

/// Worked out before anything moves, while imported hosts can still see their own groups and sign-ins.
fn imported_places(imported: &Imported) -> HashMap<Id, Place> {
    let look = Lookup::new(&imported.groups, &imported.identities);
    imported.hosts.iter().map(|h| (h.id.clone(), place(&look, h))).collect()
}

/// Groups are the same when their whole path is. Returns the ids of the new ones.
fn merge_groups(
    existing: &mut Bundle,
    waiting: Vec<Group>,
    ids: &mut Ids,
    report: &mut MergeReport,
) -> HashSet<Id> {
    let all: HashSet<Id> = waiting.iter().map(|g| g.id.clone()).collect();
    // Parents first: those without one in the file, then each one's children as it is placed.
    let mut children: HashMap<Id, Vec<usize>> = HashMap::new();
    let mut ready = VecDeque::new();
    for (at, g) in waiting.iter().enumerate() {
        match g.parent.as_ref().filter(|p| all.contains(*p)) {
            Some(p) => children.entry(p.clone()).or_default().push(at),
            None => ready.push_back(at),
        }
    }
    let mut waiting: Vec<Option<Group>> = waiting.into_iter().map(Some).collect();
    let mut here: HashMap<(Option<Id>, String), Id> = HashMap::new();
    for g in &existing.groups {
        here.entry((g.parent.clone(), g.name.to_lowercase())).or_insert_with(|| g.id.clone());
    }
    let mut taken: HashSet<Id> = existing.groups.iter().map(|g| g.id.clone()).collect();
    let mut added = HashSet::new();
    let mut first_left = 0;
    loop {
        let at = match ready.pop_front() {
            Some(at) => at,
            None => {
                // A loop: the first group left goes to the top.
                while waiting.get(first_left).is_some_and(Option::is_none) {
                    first_left += 1;
                }
                if first_left >= waiting.len() {
                    break;
                }
                first_left
            }
        };
        let Some(mut group) = waiting.get_mut(at).and_then(Option::take) else { continue };
        let old = group.id.clone();
        group.parent = group.parent.and_then(|p| ids.0.get(&p).cloned());
        let spot = (group.parent.clone(), group.name.to_lowercase());
        let id = match here.get(&spot) {
            Some(id) => id.clone(),
            None => {
                group.id = fresh(&old, taken.contains(&old));
                let id = group.id.clone();
                taken.insert(id.clone());
                here.insert(spot, id.clone());
                existing.groups.push(group);
                added.insert(id.clone());
                report.others_added += 1;
                id
            }
        };
        if let Some(kids) = children.remove(&old) {
            ready.extend(kids);
        }
        ids.0.insert(old, id);
    }
    added
}

fn merge_hosts(
    existing: &mut Bundle,
    incoming: Vec<Host>,
    places: &HashMap<Id, Place>,
    ids: &mut Ids,
    guarded: &Guarded,
    report: &mut MergeReport,
    restricted: &[bool],
) {
    // Where each host is in the list; hosts are only ever added at the end.
    let mut at: HashMap<Id, usize> = HashMap::new();
    let mut here: HashMap<Place, Vec<Id>> = HashMap::new();
    let look = Lookup::new(&existing.groups, &existing.identities);
    for (n, h) in existing.hosts.iter().enumerate() {
        at.entry(h.id.clone()).or_insert(n);
        here.entry(place(&look, h)).or_default().push(h.id.clone());
    }
    let mut added: HashMap<Place, Vec<Id>> = HashMap::new();
    let mut new: HashSet<Id> = HashSet::new();
    let mut matched: Vec<(Id, Host)> = Vec::new();
    for (n, mut host) in incoming.into_iter().enumerate() {
        let old = host.id.clone();
        let untrusted = restricted.get(n).copied().unwrap_or(false);
        let Some(spot) = places.get(&old).cloned() else { continue };
        host.group = host.group.and_then(|g| ids.0.get(&g).cloned());
        let same = same_place(existing, &at, here.get(&spot), &host).or_else(|| {
            // Hosts added from this file carry the folder's choice: so does what they are compared with.
            let mut probe = host.clone();
            if untrusted {
                probe.options.x11_untrusted = Some(true);
            }
            twin(existing, &at, added.get(&spot), &probe)
        });
        if let Some(id) = same {
            ids.0.insert(old, id.clone());
            matched.push((id, host));
            continue;
        }
        host.id = fresh(&old, at.contains_key(&old));
        if untrusted {
            host.options.x11_untrusted = Some(true);
        }
        ids.0.insert(old, host.id.clone());
        report.added.push(MergedHost { id: host.id.clone(), label: host.label.clone() });
        added.entry(spot).or_default().push(host.id.clone());
        at.insert(host.id.clone(), existing.hosts.len());
        new.insert(host.id.clone());
        existing.hosts.push(host);
    }
    let parents: HashMap<&Id, Option<&Id>> =
        existing.groups.iter().map(|g| (&g.id, g.parent.as_ref())).collect();
    let mut groups: HashMap<&Id, &Group> = HashMap::new();
    for g in &existing.groups {
        groups.entry(&g.id).or_insert(g);
    }
    // Every host has its id now, so references can be rewritten.
    for host in existing.hosts.iter_mut().filter(|h| new.contains(&h.id)) {
        ids.options(&mut host.options);
        guarded.options(&host.label, &mut host.options, report);
        if host.group.take_if(|g| guarded.group(&parents, g)).is_some() {
            let why = "it was put outside its folder, because yours signs in by itself";
            report.warnings.push(format!("{}: {why}.", host.label));
        }
        let Some(lent) = lent(&host.options, host.group.as_ref(), &groups, &guarded.mine) else { continue };
        if lent.runs {
            host.group = None;
            report.warnings.push(format!(
                "{}: it was put outside your folder {}, because that folder runs or sends something when \
                 connecting.",
                host.label, lent.folder
            ));
            continue;
        }
        let mut off = Vec::new();
        if lent.agent {
            host.options.agent_forwarding = Some(false);
            off.push("use your keys");
        }
        if lent.x11 {
            host.options.x11_forwarding = Some(false);
            off.push("open windows on your screen");
        }
        if !off.is_empty() {
            report.warnings.push(format!(
                "{}: your folder {} lets servers {}; this one may not until you allow it.",
                host.label,
                lent.folder,
                off.join(" or ")
            ));
        }
    }
    for (id, mut host) in matched {
        ids.options(&mut host.options);
        let Some(target) = at.get(&id).and_then(|n| existing.hosts.get_mut(*n)) else { continue };
        // A host of the person's is only moved into a folder that neither signs in nor starts or lends anything.
        host.group = host.group.filter(|g| {
            !guarded.group(&parents, g) && lent(&target.options, Some(g), &groups, &guarded.mine).is_none()
        });
        // What it would be given to sign in with is checked as for a new host.
        if !has_sign_in(&target.options) {
            guarded.options(&target.label, &mut host.options, report);
        }
        let changed = fill(target, host) && !new.contains(&id);
        let entry = MergedHost { id, label: target.label.clone() };
        if changed { report.updated.push(entry) } else { report.skipped.push(entry) }
    }
}

/// Of several saved hosts with the same place, the one with the same name, else the first.
fn same_place(existing: &Bundle, at: &HashMap<Id, usize>, list: Option<&Vec<Id>>, host: &Host) -> Option<Id> {
    let list = list?;
    let named = |id: &&Id| {
        at.get(*id)
            .and_then(|n| existing.hosts.get(*n))
            .is_some_and(|h| h.id == **id && h.label == host.label)
    };
    list.iter().find(named).or_else(|| list.first()).cloned()
}

/// The same host twice in one file is one host; another name, folder or setting makes it another.
fn twin(existing: &Bundle, at: &HashMap<Id, usize>, list: Option<&Vec<Id>>, host: &Host) -> Option<Id> {
    let same = |h: &&Host| {
        let alike = h.label == host.label && h.group == host.group;
        (alike || is_hidden(host) || is_hidden(h)) && same_settings(&h.options, &host.options)
    };
    list?.iter().filter_map(|id| existing.hosts.get(*at.get(id)?)).find(same).map(|h| h.id.clone())
}

/// Same apart from references, whose ids differ from file to file.
fn same_settings(a: &Options, b: &Options) -> bool {
    let plain = |o: &Options| Options { key: None, identity: None, jump: None, ..o.clone() };
    plain(a) == plain(b)
}

/// The directives kept for a host, one a line, and after them those of `new` it lacks. Of a directive that has one
/// value the one that was there stays, as a file never changes what a host has; one that adds up gets the lines
/// that aren't there yet.
fn with_new_lines(had: &str, new: &str) -> String {
    let key = |line: &str| lexer::split(line).ok().flatten().map(|l| directives::key_of(&l.key));
    let adds_up = |key: &str| {
        directives::lookup(key).is_some_and(|d| d.multiplicity == directives::Multiplicity::Accumulate)
    };
    let there: HashSet<String> = had.lines().filter_map(key).collect();
    let mut lines: Vec<&str> = had.lines().collect();
    for line in new.lines() {
        let lacks = key(line).is_some_and(|k| adds_up(&k) || !there.contains(&k));
        if lacks && !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// Give a host what it lacks. Returns true when something changed.
fn fill(target: &mut Host, mut host: Host) -> bool {
    if has_sign_in(&target.options) {
        super::forget_other_keys(&mut host.extra);
    }
    let before = target.clone();
    if is_hidden(target) && !is_hidden(&host) {
        target.extra.remove(HIDDEN);
        target.label.clone_from(&host.label);
    }
    if target.group.is_none() {
        target.group = host.group;
    }
    if target.notes.is_empty() {
        target.notes = host.notes;
    }
    for tag in host.tags {
        if !target.tags.contains(&tag) {
            target.tags.push(tag);
        }
    }
    // Settings kept only to be written back: nothing here uses them.
    for key in [super::ssh_config::PRESERVED, super::ssh_config::INACTIVE] {
        let Some(new) = host.extra.get(key) else { continue };
        let had = target.extra.get(key).map(String::as_str).unwrap_or_default();
        let kept = with_new_lines(had, new);
        if kept != had {
            target.extra.insert(key.to_string(), kept);
        }
    }
    let (t, h) = (&mut target.options, host.options);
    let signs_in = has_sign_in(t);
    macro_rules! take {
        ($($field:ident),* $(,)?) => {$( if t.$field.is_none() { t.$field = h.$field; } )*};
    }
    if !signs_in {
        take!(identity, key);
    }
    // How a host that is already here is reached, what it starts, and what it may use of this computer stay
    // as the person set them: a file never changes those.
    take!(keepalive_secs, compression, follow_folder, remote_folder, theme, font_size, term, charset);
    take!(backspace_is_ctrl_h, paste_delay_ms, highlight, lock_title);
    if let Some(jump) = &mut t.jump {
        jump.retain(|id| *id != target.id);
    }
    if t.jump.as_ref().is_some_and(Vec::is_empty) {
        t.jump = None;
    }
    *target != before
}
