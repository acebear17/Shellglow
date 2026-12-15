// SPDX-License-Identifier: GPL-3.0-only
//! The hosts a snippet can run on: in a set order, searched, and chosen. A search only changes what is listed,
//! never what is chosen.

use crate::hosts::GroupTree;
use crate::model::{Host, Id, Protocol};
use std::collections::{BTreeSet, HashSet};

/// A host that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: Id,
    pub label: String,
    pub address: String,
    /// "Company / Production"; empty for a host in no group.
    pub group: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    /// What a search looks through, in small letters.
    words: String,
}

/// The SSH hosts, each once: favourites first, as on the Hosts page, then by name with the numbers in it counted
/// (web-2 before web-10), then by address.
pub fn list(hosts: &[Host], groups: &GroupTree) -> Vec<Target> {
    let mut seen = HashSet::new();
    let mut targets: Vec<Target> = hosts
        .iter()
        .filter(|h| h.protocol == Protocol::Ssh && seen.insert(h.id.as_str()))
        .map(|h| {
            let group = groups.path(h.group.as_deref()).to_string();
            let words = format!("{}\n{}\n{group}\n{}", h.label, h.address, h.tags.join("\n")).to_lowercase();
            Target {
                id: h.id.clone(),
                label: h.label.clone(),
                address: h.address.clone(),
                group,
                tags: h.tags.clone(),
                favorite: h.favorite,
                words,
            }
        })
        .collect();
    targets.sort_by_cached_key(|t| {
        (!t.favorite, Natural::new(&t.label), Natural::new(&t.address), t.id.clone())
    });
    targets
}

/// The places in `targets` of the hosts that have every word of `search` in their name, address, group or tags.
pub fn matching(targets: &[Target], search: &str) -> Vec<usize> {
    let words: Vec<String> = search.to_lowercase().split_whitespace().map(str::to_string).collect();
    targets
        .iter()
        .enumerate()
        .filter(|(_, t)| words.iter().all(|w| t.words.contains(w.as_str())))
        .map(|(i, _)| i)
        .collect()
}

/// A text as it sorts for a person: letters without case, and a run of digits by its value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Natural(Vec<Part>);

/// Digits come before letters, as they do in plain order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// How long it is without its leading zeros, those digits, and how many zeros led.
    Number(usize, String, usize),
    Letter(char),
}

impl Natural {
    fn new(text: &str) -> Self {
        let mut parts = Vec::new();
        let mut chars = text.chars().flat_map(char::to_lowercase).peekable();
        while let Some(c) = chars.next() {
            if !c.is_ascii_digit() {
                parts.push(Part::Letter(c));
                continue;
            }
            let mut digits = String::from(c);
            while let Some(d) = chars.next_if(char::is_ascii_digit) {
                digits.push(d);
            }
            let value = digits.trim_start_matches('0');
            parts.push(Part::Number(value.len(), value.to_string(), digits.len() - value.len()));
        }
        Self(parts)
    }
}

/// The hosts a person chose, by id: each once, whatever is listed meanwhile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen(BTreeSet<Id>);

impl Chosen {
    pub fn contains(&self, id: &str) -> bool {
        self.0.contains(id)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn toggle(&mut self, id: &str) {
        if !self.0.remove(id) {
            self.0.insert(id.into());
        }
    }
    /// Choose these too.
    pub fn add<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        self.0.extend(ids.into_iter().map(str::to_string));
    }
    /// Choose these no longer.
    pub fn remove<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        for id in ids {
            self.0.remove(id);
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// Forget what isn't there any more: a host removed, or no longer an SSH one.
    pub fn keep_only(&mut self, targets: &[Target]) {
        let there: HashSet<&str> = targets.iter().map(|t| t.id.as_str()).collect();
        self.0.retain(|id| there.contains(id.as_str()));
    }
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

impl FromIterator<Id> for Chosen {
    fn from_iter<T: IntoIterator<Item = Id>>(ids: T) -> Self {
        Self(ids.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Group;

    fn host(id: &str, label: &str, address: &str) -> Host {
        Host { id: id.into(), label: label.into(), address: address.into(), ..Host::default() }
    }
    fn names(targets: &[Target], at: &[usize]) -> Vec<String> {
        at.iter().filter_map(|i| targets.get(*i)).map(|t| t.label.clone()).collect()
    }
    fn all(targets: &[Target]) -> Vec<String> {
        targets.iter().map(|t| t.label.clone()).collect()
    }

    #[test]
    fn numbers_in_names_are_counted_and_favourites_come_first() {
        let mut hosts = vec![
            host("1", "Server-10", "a"),
            host("2", "server-2", "a"),
            host("3", "Server-1", "a"),
            host("4", "zeta", "a"),
            host("5", "Äpfel-2", "a"),
            host("6", "äpfel-10", "a"),
            host("7", "server-02", "a"),
        ];
        hosts.push(Host { favorite: true, ..host("8", "zz-favourite", "a") });
        let groups = GroupTree::default();
        let found = list(&hosts, &groups);
        assert_eq!(
            all(&found),
            ["zz-favourite", "Server-1", "server-2", "server-02", "Server-10", "zeta", "Äpfel-2", "äpfel-10"]
        );
        // The order doesn't depend on the order they were kept in.
        hosts.reverse();
        assert_eq!(list(&hosts, &groups), found);
        assert!(Natural::new("10.0.0.9") < Natural::new("10.0.0.10"));
    }

    #[test]
    fn only_ssh_hosts_are_listed_each_once() {
        let mut hosts = vec![host("1", "web", "a"), host("1", "web", "a")];
        hosts.push(Host { protocol: Protocol::Telnet, ..host("2", "switch", "b") });
        assert_eq!(all(&list(&hosts, &GroupTree::default())), ["web"]);
    }

    #[test]
    fn a_search_looks_at_names_addresses_groups_and_tags_without_case() {
        let group = |id: &str, name: &str, parent: Option<&str>| Group {
            id: id.into(),
            name: name.into(),
            parent: parent.map(Into::into),
            ..Group::default()
        };
        let groups = GroupTree::new(vec![group("c", "Company", None), group("p", "Produção", Some("c"))]);
        let mut web = host("1", "Web-1", "10.0.0.5");
        web.group = Some("p".into());
        web.tags = vec!["EU".into()];
        let db = host("2", "db-1", "db.internal");
        let targets = list(&[web, db], &groups);
        for search in ["web", "WEB", "10.0.0", "produção", "PRODUÇÃO", "company / prod", "eu", "web eu"] {
            assert_eq!(names(&targets, &matching(&targets, search)), ["Web-1"], "{search}");
        }
        assert_eq!(names(&targets, &matching(&targets, "internal")), ["db-1"]);
        assert_eq!(matching(&targets, "  "), [0, 1]);
        assert!(matching(&targets, "web db").is_empty());
    }

    #[test]
    fn a_choice_lasts_through_searches_and_loses_only_what_is_gone() {
        let hosts = [host("1", "web-1", "a"), host("2", "web-2", "a"), host("3", "db-1", "a")];
        let targets = list(&hosts, &GroupTree::default());
        let ids = |search: &str| -> Vec<String> {
            matching(&targets, search).iter().filter_map(|i| targets.get(*i)).map(|t| t.id.clone()).collect()
        };
        let mut chosen = Chosen::default();
        chosen.add(ids("db").iter().map(String::as_str));
        chosen.add(ids("web").iter().map(String::as_str));
        chosen.add(ids("web").iter().map(String::as_str));
        assert_eq!(chosen.len(), 3);
        chosen.remove(ids("web").iter().map(String::as_str));
        assert_eq!(chosen.ids().collect::<Vec<_>>(), ["3"]);
        chosen.toggle("1");
        chosen.toggle("gone");
        chosen.keep_only(&targets);
        assert_eq!(chosen.ids().collect::<Vec<_>>(), ["1", "3"]);
        chosen.toggle("1");
        chosen.clear();
        assert!(chosen.is_empty());
    }

    #[test]
    fn ten_thousand_hosts_are_listed_and_searched() {
        let hosts: Vec<Host> =
            (0..10_000).map(|i| host(&i.to_string(), &format!("node-{i}"), "10.0.0.1")).collect();
        let targets = list(&hosts, &GroupTree::default());
        assert_eq!(targets.len(), 10_000);
        assert_eq!(targets.first().map(|t| t.label.as_str()), Some("node-0"));
        assert_eq!(targets.last().map(|t| t.label.as_str()), Some("node-9999"));
        assert_eq!(matching(&targets, "node-99").len(), 111);
    }
}
