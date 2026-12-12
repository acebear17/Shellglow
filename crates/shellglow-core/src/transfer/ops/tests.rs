// SPDX-License-Identifier: GPL-3.0-only
//! File operations over an in-memory file system and this computer's own.

use super::*;
use crate::fs::{Capabilities, Capability, EntryKind};
use crate::transfer::local::LocalFs;
use crate::transfer::pattern::{Filter, Pattern};
use crate::transfer::testing::{MemFs, TempDir};
use regex::Regex;
use std::sync::{Arc, Mutex};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| n.to_string()).collect()
}

fn tree() -> MemFs {
    let fs = MemFs::new("a");
    fs.put("/p/README.md", b"hello", 100);
    fs.put("/p/src/main.rs", b"fn main() {}", 200);
    fs.put("/p/src/deep/er/mod.RS", b"x", 300);
    fs.put("/p/.hidden/secret.txt", b"s", 400);
    fs.put("/p/big.bin", &[0; 5000], 500);
    fs
}

async fn find(fs: &MemFs, query: SearchQuery) -> (Vec<String>, SearchSummary) {
    let mut out = Vec::new();
    let summary = search(fs, "/p", &query, &Cancel::new(), &mut |f: Found| {
        out.push(f.path);
        true
    })
    .await
    .unwrap();
    out.sort();
    (out, summary)
}

#[tokio::test]
async fn searching_filters_by_everything_asked() {
    let fs = tree();
    let files = SearchQuery { kinds: vec![EntryKind::File], ..Default::default() };
    let (all, summary) = find(&fs, files.clone()).await;
    assert_eq!(all, ["/p/README.md", "/p/big.bin", "/p/src/deep/er/mod.RS", "/p/src/main.rs"]);
    assert!(!summary.stopped && summary.problems.is_empty());
    assert_eq!(summary.folders_walked, 4);
    let (hidden, _) = find(&fs, SearchQuery { include_hidden: true, ..files.clone() }).await;
    assert!(hidden.contains(&"/p/.hidden/secret.txt".to_string()));
    let (rs, _) = find(&fs, SearchQuery { extensions: names(&["rs"]), ..files.clone() }).await;
    assert_eq!(rs, ["/p/src/deep/er/mod.RS", "/p/src/main.rs"]);
    let named = |n| SearchQuery { name: Some(n), ..files.clone() };
    let (wild, _) = find(&fs, named(NameMatch::Wildcard(Pattern::new("src/*.rs", false).unwrap()))).await;
    assert_eq!(wild, ["/p/src/main.rs"]);
    let (regex, _) = find(&fs, named(NameMatch::Regex(Regex::new(r"^b.*\.bin$").unwrap()))).await;
    assert_eq!(regex, ["/p/big.bin"]);
    let contains = NameMatch::Contains { text: "readme".into(), ignore_case: true };
    assert_eq!(find(&fs, named(contains)).await.0, ["/p/README.md"]);
    let (sized, _) =
        find(&fs, SearchQuery { min_size: Some(10), max_size: Some(100), ..files.clone() }).await;
    assert_eq!(sized, ["/p/src/main.rs"]);
    let dated = SearchQuery { modified_after: Some(200), modified_before: Some(300), ..files.clone() };
    assert_eq!(find(&fs, dated).await.0, ["/p/src/deep/er/mod.RS", "/p/src/main.rs"]);
    let (shallow, _) = find(&fs, SearchQuery { max_depth: Some(0), ..files.clone() }).await;
    assert_eq!(shallow, ["/p/README.md", "/p/big.bin"]);
    let exclude = Some(Filter::new(&[], &names(&["deep"]), false).unwrap());
    assert!(!find(&fs, SearchQuery { exclude, ..files.clone() }).await.0.iter().any(|p| p.contains("deep")));
    let (folders, _) = find(&fs, SearchQuery { kinds: vec![EntryKind::Folder], ..Default::default() }).await;
    assert_eq!(folders, ["/p/src", "/p/src/deep", "/p/src/deep/er"]);
    let (_, summary) = find(&fs, SearchQuery { max_results: Some(1), ..files }).await;
    assert!(summary.stopped && summary.found == 1);
}

#[tokio::test]
async fn a_search_stops_when_cancelled_and_goes_on_past_unreadable_folders() {
    let fs = tree();
    let cancel = Cancel::new();
    cancel.cancel();
    let result = search(&fs, "/p", &SearchQuery::default(), &cancel, &mut |_| true).await;
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(search(&fs, "/nowhere", &SearchQuery::default(), &Cancel::new(), &mut |_| true).await.is_err());
    // Stopping from inside the sink.
    let summary = search(&fs, "/p", &SearchQuery::default(), &Cancel::new(), &mut |_| false).await.unwrap();
    assert!(summary.stopped);
    assert_eq!(summary.found, 1);
}

#[tokio::test]
async fn searching_this_computer_finds_unicode_and_long_names() {
    let dir = TempDir::new();
    let fs = LocalFs::new();
    let long = format!("{}.txt", "n".repeat(200));
    for name in ["Ünïcödé 文件.txt", "emoji 🚀.txt", long.as_str()] {
        write_whole(&fs, &join(&dir.path(), name), b"x", None).await.unwrap();
    }
    let query = SearchQuery { extensions: names(&["TXT"]), ..Default::default() };
    let mut found = Vec::new();
    search(&fs, &dir.path(), &query, &Cancel::new(), &mut |f| {
        found.push(f.entry.name);
        true
    })
    .await
    .unwrap();
    assert_eq!(found.len(), 3);
    assert!(found.iter().any(|n| n == "Ünïcödé 文件.txt"));
}

#[tokio::test]
async fn folder_size_adds_up_thousands_of_files() {
    let fs = MemFs::new("a");
    for i in 0..3000 {
        fs.put(&format!("/big/d{}/f{i}", i % 50), &[0; 10], 0);
    }
    let seen = Arc::new(Mutex::new(0u64));
    let counted = seen.clone();
    let size =
        folder_size(&fs, "/big", &Cancel::new(), &mut |s| *counted.lock().unwrap() = s.files).await.unwrap();
    assert_eq!((size.bytes, size.files, size.folders, size.complete), (30_000, 3000, 50, true));
    assert_eq!(*seen.lock().unwrap(), 3000);
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(folder_size(&fs, "/big", &cancel, &mut |_| {}).await, Err(Error::Cancelled)));
}

#[cfg(unix)]
#[tokio::test]
async fn links_are_counted_and_described_but_never_followed() {
    let dir = TempDir::new();
    let fs = LocalFs::new();
    let root = dir.path();
    write_whole(&fs, &join(&root, "a"), b"12345", None).await.unwrap();
    std::os::unix::fs::symlink("/", dir.0.join("loop")).unwrap();
    std::os::unix::fs::symlink("missing", dir.0.join("broken")).unwrap();
    let size = folder_size(&fs, &root, &Cancel::new(), &mut |_| {}).await.unwrap();
    assert_eq!((size.bytes, size.files, size.links), (5, 1, 2));
    let broken = link_info(&fs, &join(&root, "broken")).await.unwrap();
    assert_eq!((broken.target.as_str(), broken.resolves_to), ("missing", None));
    let info = metadata(&fs, &join(&root, "broken")).await.unwrap();
    assert_eq!((info.entry.kind, info.link_target.as_deref()), (EntryKind::Link, Some("missing")));
    let info = metadata(&fs, &join(&root, "a")).await.unwrap();
    assert_eq!((info.entry.size, info.link_target), (5, None));
}

#[tokio::test]
async fn links_and_space_are_refused_where_a_place_has_none() {
    let fs = MemFs::new("a");
    fs.put("/a", b"1", 1);
    assert!(matches!(link_info(&fs, "/a").await, Err(Error::Unsupported(_))));
    assert!(matches!(space(&fs, "/a").await, Err(Error::Unsupported(_))));
    assert_eq!(version(&fs, "/a").await.unwrap().size, 1);
}

#[tokio::test]
async fn reading_is_bounded_and_writing_replaces_whole() {
    let fs = MemFs::new("a");
    fs.stage_writes();
    fs.put("/a", &[7; 600_000], 1);
    assert_eq!(read_bounded(&fs, "/a", 600_000).await.unwrap().len(), 600_000);
    assert!(
        matches!(read_bounded(&fs, "/a", 599_999).await, Err(Error::Invalid(m)) if m.contains("too large"))
    );
    fs.set_listed_size(Some(1));
    // It says it is small and is not: refused, not cut short.
    assert!(matches!(read_bounded(&fs, "/a", 1000).await, Err(Error::Invalid(_))));
    assert!(fs.open_readers().is_empty());
    fs.set_listed_size(None);
    let big: Vec<u8> = (0..700_000u32).map(|i| i as u8).collect();
    write_whole(&fs, "/a", &big, None).await.unwrap();
    assert_eq!(fs.get("/a").unwrap(), big);
    // A write that fails half-way leaves the old one.
    fs.fail_writes_after(Some(300_000));
    assert!(write_whole(&fs, "/a", &[1; 600_000], None).await.is_err());
    assert_eq!(fs.get("/a").unwrap(), big);
    assert!(fs.has_partial("/a"), "what was written waits beside the old file");
    fs.fail_writes_after(None);
    fs.fail_reads_after(Some(300_000));
    assert!(
        matches!(read_bounded(&fs, "/a", 1_000_000).await, Err(Error::Connect(_))),
        "a lost connection is told"
    );
    fs.fail_reads_after(None);
    write_whole(&fs, "/empty", b"", Some(0o600)).await.unwrap();
    assert_eq!(fs.get("/empty").unwrap(), b"");
    assert!(matches!(write_whole(&fs, "/", b"x", None).await, Err(Error::Invalid(_))));
}

#[tokio::test]
async fn missing_folders_are_made_and_files_in_the_way_are_not() {
    let fs = MemFs::new("a");
    make_folders(&fs, "/x/y/z/").await.unwrap();
    make_folders(&fs, "/x/y").await.unwrap();
    assert_eq!(fs.stat("/x/y/z").await.unwrap().kind, EntryKind::Folder);
    fs.put("/f", b"1", 1);
    assert!(matches!(make_folders(&fs, "/f/sub").await, Err(Error::Invalid(_))));
    let dir = TempDir::new();
    let local = LocalFs::new();
    make_folders(&local, &join(&dir.path(), "a/b/c")).await.unwrap();
    assert!(dir.0.join("a/b/c").is_dir());
}

fn rules(list: &[RenameRule]) -> Vec<RenameRule> {
    list.to_vec()
}

#[test]
fn rules_make_names_in_order() {
    let n = |name: &str, i: usize, r: &[RenameRule], whole: bool| {
        rename::new_name(name, i, r, RenameOptions { apply_to_extension: whole }).unwrap()
    };
    let prefix = RenameRule::Prefix("new-".into());
    assert_eq!(n("a.txt", 0, std::slice::from_ref(&prefix), false), "new-a.txt");
    assert_eq!(n("a.txt", 0, &[RenameRule::Suffix("_v2".into())], false), "a_v2.txt");
    assert_eq!(n(".bashrc", 0, &[RenameRule::Suffix("_v2".into())], false), ".bashrc_v2");
    let find = RenameRule::FindReplace { find: "IMG".into(), replace: "Photo $1".into(), ignore_case: true };
    assert_eq!(n("img_01.JPG", 0, &[find], false), "Photo $1_01.JPG", "the replacement is plain text");
    let regex =
        RenameRule::RegexReplace { regex: Regex::new(r"(\d+)-(\d+)").unwrap(), replacement: "$2-$1".into() };
    assert_eq!(n("12-34.log", 0, &[regex], false), "34-12.log");
    let number = RenameRule::Number {
        start: 5,
        step: 5,
        width: 3,
        position: NumberPosition::Suffix,
        separator: "_".into(),
    };
    assert_eq!(n("shot.png", 2, &[number], false), "shot_015.png");
    let lower = RenameRule::Case(CaseChange::Title);
    assert_eq!(n("hello WORLD-again.TXT", 0, &[lower], false), "Hello World-Again.TXT");
    let ext = RenameRule::Extension(ExtensionChange::Replace("jpeg".into()));
    assert_eq!(n("a.jpg", 0, &[prefix, ext], false), "new-a.jpeg");
    assert_eq!(n("a.JPG", 0, &[RenameRule::Extension(ExtensionChange::Lower)], false), "a.jpg");
    assert_eq!(n("a.tar", 0, &[RenameRule::Extension(ExtensionChange::Remove)], true), "a");
}

#[tokio::test]
async fn previews_show_every_clash_before_anything_moves() {
    let fs = MemFs::new("a");
    for name in ["a.txt", "b.txt", "c.txt", "taken-d.txt"] {
        fs.put(&format!("/r/{name}"), name.as_bytes(), 1);
    }
    let same = RenameRule::FindReplace { find: "b".into(), replace: "a".into(), ignore_case: false };
    let shown =
        preview(&fs, "/r", &names(&["a.txt", "b.txt"]), &[same], RenameOptions::default()).await.unwrap();
    assert_eq!(shown[0].issue, Some(RenameIssue::Unchanged));
    assert_eq!(shown[1].issue, Some(RenameIssue::ExistsAlready), "the one that stays is in the way");
    let x = RenameRule::RegexReplace { regex: Regex::new(".").unwrap(), replacement: "x".into() };
    let shown =
        preview(&fs, "/r", &names(&["a.txt", "b.txt"]), &[x], RenameOptions::default()).await.unwrap();
    assert!(shown.iter().all(|p| p.issue == Some(RenameIssue::DuplicateTarget)), "{shown:?}");
    let taken = rules(&[RenameRule::Prefix("taken-".into())]);
    let shown = preview(&fs, "/r", &names(&["d.txt"]), &taken, RenameOptions::default()).await.unwrap();
    assert_eq!(shown[0].issue, Some(RenameIssue::ExistsAlready));
    assert!(matches!(apply(&fs, "/r", &shown, &Cancel::new()).await, Err(Error::Invalid(_))));
    let bad = rules(&[RenameRule::Prefix("x/".into())]);
    let shown = preview(&fs, "/r", &names(&["a.txt"]), &bad, RenameOptions::default()).await.unwrap();
    assert!(matches!(shown[0].issue, Some(RenameIssue::InvalidName(_))));
    let long = rules(&[RenameRule::Prefix("é".repeat(200))]);
    let shown = preview(&fs, "/r", &names(&["a.txt"]), &long, RenameOptions::default()).await.unwrap();
    assert!(matches!(shown[0].issue, Some(RenameIssue::InvalidName(_))), "255 bytes, not characters");
    // Letter case: two names that are one there.
    fs.ignore_case();
    let upper = rules(&[RenameRule::Case(CaseChange::Upper), RenameRule::Extension(ExtensionChange::Upper)]);
    let shown =
        preview(&fs, "/r", &names(&["a.txt", "A.txt"]), &upper, RenameOptions::default()).await.unwrap();
    assert!(shown.iter().all(|p| p.issue == Some(RenameIssue::DuplicateTarget)), "{shown:?}");
    let shown = preview(&fs, "/r", &names(&["a.txt"]), &upper, RenameOptions::default()).await.unwrap();
    assert_eq!(shown[0].issue, None, "only its letter case changes");
}

#[tokio::test]
async fn swaps_and_chains_are_renamed_without_losing_anything() {
    let fs = MemFs::new("a");
    for name in ["1", "2", "3"] {
        fs.put(&format!("/s/{name}"), name.as_bytes(), 1);
    }
    let swap = vec![
        RenamePreview { from: "1".into(), to: "2".into(), issue: None },
        RenamePreview { from: "2".into(), to: "1".into(), issue: None },
        RenamePreview { from: "3".into(), to: "4".into(), issue: None },
    ];
    let done = apply(&fs, "/s", &swap, &Cancel::new()).await.unwrap();
    assert!(done.iter().all(|r| r.outcome.is_ok()), "{done:?}");
    assert_eq!(fs.get("/s/1").unwrap(), b"2");
    assert_eq!(fs.get("/s/2").unwrap(), b"1");
    assert_eq!(fs.get("/s/4").unwrap(), b"3");
    assert!(!fs.paths().iter().any(|p| p.contains("shellglow-rename")), "{:?}", fs.paths());
    // Something that appeared meanwhile is never replaced.
    let preview = vec![RenamePreview { from: "4".into(), to: "new".into(), issue: None }];
    fs.put("/s/new", b"someone else's", 1);
    let done = apply(&fs, "/s", &preview, &Cancel::new()).await.unwrap();
    assert!(done[0].outcome.is_err());
    assert_eq!(fs.get("/s/new").unwrap(), b"someone else's");
    assert_eq!(fs.get("/s/4").unwrap(), b"3");
    let cancel = Cancel::new();
    cancel.cancel();
    let done = apply(&fs, "/s", &swap, &cancel).await.unwrap();
    assert!(done.iter().all(|r| r.outcome.is_err()));
    assert_eq!(fs.get("/s/1").unwrap(), b"2");
}

#[tokio::test]
async fn renaming_works_on_this_computer_with_unicode_names() {
    let dir = TempDir::new();
    let fs = LocalFs::new();
    let root = dir.path();
    for name in ["文件 a.txt", "文件 b.txt"] {
        write_whole(&fs, &join(&root, name), name.as_bytes(), None).await.unwrap();
    }
    let number = RenameRule::Number {
        start: 1,
        step: 1,
        width: 2,
        position: NumberPosition::Prefix,
        separator: " ".into(),
    };
    let shown =
        preview(&fs, &root, &names(&["文件 a.txt", "文件 b.txt"]), &[number], RenameOptions::default())
            .await
            .unwrap();
    let done = apply(&fs, &root, &shown, &Cancel::new()).await.unwrap();
    assert!(done.iter().all(|r| r.outcome.is_ok()), "{done:?}");
    assert!(dir.0.join("01 文件 a.txt").exists() && dir.0.join("02 文件 b.txt").exists());
}

#[test]
fn permission_changes_read_like_chmod() {
    let both = |c: ModeChange| PermissionChange::both(c);
    assert_eq!(PermissionChange::parse("750").unwrap(), both(ModeChange::Set(0o750)));
    assert_eq!(PermissionChange::parse("a+r").unwrap(), both(ModeChange::Adjust { add: 0o444, remove: 0 }));
    let x = PermissionChange::parse("u+rwX,go-w").unwrap();
    assert_eq!(x.files.apply(Some(0o666)), Some(0o644));
    assert_eq!(x.folders.apply(Some(0o676)), Some(0o754));
    let only = PermissionChange::parse("o=").unwrap();
    assert_eq!(only.files.apply(Some(0o777)), Some(0o770));
    for bad in ["", "9", "77777", "u+q", "z+r", "rwx"] {
        assert!(PermissionChange::parse(bad).is_err(), "{bad}");
    }
    assert_eq!(ModeChange::add(0o111).apply(None), None);
    assert_eq!(ModeChange::add(0o1).then(ModeChange::remove(0o1)).apply(Some(0o755)), Some(0o754));
}

#[tokio::test]
async fn permissions_are_previewed_then_changed_below_a_folder() {
    let fs = MemFs::new("a");
    fs.put("/w/a", b"1", 1);
    fs.put("/w/b/c", b"1", 1);
    fs.chmod("/w/b/c", 0o600).await.unwrap();
    let change = PermissionChange { files: ModeChange::Set(0o600), folders: ModeChange::remove(0o055) };
    let cancel = Cancel::new();
    let shown = preview_permissions(&fs, "/w", &change, true, &cancel).await.unwrap();
    // The root and its folder change, and so does one file; the other is as asked already.
    assert_eq!((shown.files, shown.folders, shown.unchanged), (1, 2, 1));
    let mut told = Vec::new();
    let report = apply_permissions(&fs, "/w", &change, true, &cancel, &mut |p| told.push(p.to_string()))
        .await
        .unwrap();
    assert_eq!((report.changed, report.unchanged, report.failed_total, report.cancelled), (3, 1, 0, false));
    assert_eq!(told, ["/w/a", "/w/b", "/w"], "folders last, the deepest first");
    assert_eq!(fs.stat("/w/b").await.unwrap().mode, Some(0o700));
    assert_eq!(fs.stat("/w/b/c").await.unwrap().mode, Some(0o600));
    let alone = preview_permissions(&fs, "/w", &PermissionChange::parse("700").unwrap(), false, &cancel)
        .await
        .unwrap();
    assert_eq!((alone.files, alone.folders, alone.unchanged), (0, 0, 1));
    let cancel = Cancel::new();
    cancel.cancel();
    let change = PermissionChange::parse("777").unwrap();
    let report = apply_permissions(&fs, "/w", &change, true, &cancel, &mut |_| {}).await.unwrap();
    assert!(report.cancelled);
    assert_eq!(report.changed, 0);
}

#[tokio::test]
async fn permissions_are_refused_where_there_are_none_and_tried_where_only_trying_tells() {
    let fs = MemFs::new("a");
    fs.put("/w/a", b"1", 1);
    let change = PermissionChange::parse("700").unwrap();
    let cancel = Cancel::new();
    fs.set_capabilities(Some(Capabilities::basic()));
    let refused = apply_permissions(&fs, "/w", &change, true, &cancel, &mut |_| {}).await;
    assert!(matches!(refused, Err(Error::Unsupported(_))));
    fs.set_capabilities(Some(Capabilities::basic().maybe([Capability::Permissions])));
    let report = apply_permissions(&fs, "/w", &change, true, &cancel, &mut |_| {}).await.unwrap();
    assert_eq!((report.changed, report.failed_total), (2, 0));
}

#[cfg(unix)]
#[tokio::test]
async fn a_tree_of_files_is_locked_down_from_the_inside_out() {
    let dir = TempDir::new();
    let fs = LocalFs::new();
    write_whole(&fs, &join(&dir.path(), "f"), b"1", None).await.unwrap();
    make_folders(&fs, &join(&dir.path(), "a/b")).await.unwrap();
    write_whole(&fs, &join(&dir.path(), "a/b/g"), b"1", None).await.unwrap();
    // Taking read and execute from every folder still reaches what is in them.
    let change = PermissionChange { files: ModeChange::Set(0o640), folders: ModeChange::remove(0o055) };
    let report =
        apply_permissions(&fs, &dir.path(), &change, true, &Cancel::new(), &mut |_| {}).await.unwrap();
    assert_eq!(report.failed_total, 0, "{report:?}");
    assert_eq!(fs.stat(&join(&dir.path(), "a/b/g")).await.unwrap().mode, Some(0o640));
    assert_eq!(fs.stat(&join(&dir.path(), "a/b")).await.unwrap().mode.map(|m| m & 0o055), Some(0));
}

#[tokio::test]
async fn a_root_that_is_a_link_is_not_followed() {
    let fs = tree();
    fs.link("/shortcut", "/p");
    let cancel = Cancel::new();
    let size = folder_size(&fs, "/shortcut", &cancel, &mut |_| {}).await.unwrap();
    assert_eq!((size.links, size.files, size.bytes, size.complete), (1, 0, 0, true));
    let change = PermissionChange::parse("700").unwrap();
    let shown = preview_permissions(&fs, "/shortcut", &change, true, &cancel).await.unwrap();
    assert_eq!((shown.links, shown.files, shown.folders, shown.unchanged), (1, 0, 0, 0));
    let report = apply_permissions(&fs, "/shortcut", &change, true, &cancel, &mut |_| {}).await.unwrap();
    assert_eq!((report.changed, report.failed_total), (0, 0));
    assert_eq!(fs.stat("/p").await.unwrap().mode, Some(0o755));
    assert_eq!(fs.stat("/p/README.md").await.unwrap().mode, Some(0o644));
}

#[tokio::test]
async fn a_search_for_no_finds_gives_none_and_stops_inside_a_folder() {
    let fs = tree();
    let none = SearchQuery { max_results: Some(0), ..Default::default() };
    let (found, summary) = find(&fs, none).await;
    assert!(found.is_empty() && summary.stopped && summary.found == 0);
    let cancel = Cancel::new();
    let mut found = 0;
    let result = search(&fs, "/p", &SearchQuery::default(), &cancel, &mut |_| {
        found += 1;
        cancel.cancel();
        true
    })
    .await;
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(found, 1, "the rest of the folder is left alone");
}

#[tokio::test]
async fn what_is_known_about_a_file_is_of_one_moment() {
    let fs = MemFs::new("a");
    fs.put("/a", b"1", 1);
    // It grows between the two looks, once.
    fs.change_after_looks(1);
    let info = metadata(&fs, "/a").await.unwrap();
    assert_eq!((info.entry.size, info.version.size), (2, 2));
    fs.change_after_looks(usize::MAX);
    assert!(matches!(metadata(&fs, "/a").await, Err(Error::Invalid(m)) if m.contains("kept changing")));
}

#[tokio::test]
async fn a_file_written_over_in_its_place_is_said_to_be_incomplete() {
    let fs = MemFs::new("a");
    fs.put("/a", b"old", 1);
    fs.fail_writes_after(Some(300_000));
    let failed = write_whole(&fs, "/a", &[1; 600_000], None).await;
    assert!(matches!(failed, Err(Error::Invalid(m)) if m.contains("incomplete")));
    // One that was not there before just isn't whole.
    let failed = write_whole(&fs, "/b", &[1; 600_000], None).await;
    assert!(matches!(failed, Err(Error::Io(_))));
}

#[tokio::test]
async fn names_that_lead_out_of_the_folder_are_never_renamed() {
    let fs = MemFs::new("a");
    fs.put("/secret", b"1", 1);
    fs.put("/r/a", b"1", 1);
    let prefix = rules(&[RenameRule::Prefix("x-".into())]);
    for from in ["../secret", "..", "", "sub/a"] {
        let shown = preview(&fs, "/r", &names(&[from]), &prefix, RenameOptions::default()).await.unwrap();
        assert!(matches!(shown[0].issue, Some(RenameIssue::InvalidName(_))), "{from:?}");
    }
    // A preview made by hand is looked at again.
    for (from, to) in [("../secret", "b"), ("a", "../b"), ("a", "sub/b"), ("a", "..")] {
        let made = [RenamePreview { from: from.into(), to: to.into(), issue: None }];
        assert!(
            matches!(apply(&fs, "/r", &made, &Cancel::new()).await, Err(Error::Invalid(_))),
            "{from} {to}"
        );
    }
    assert_eq!(fs.paths(), ["/r", "/r/a", "/secret"]);
}

#[tokio::test]
async fn a_link_that_leads_nowhere_is_not_renamed_over() {
    let fs = MemFs::new("a");
    fs.put("/r/a", b"1", 1);
    fs.put("/r/c", b"2", 1);
    fs.link("/r/b", "/nowhere");
    let prefix = RenameRule::FindReplace { find: "a".into(), replace: "b".into(), ignore_case: false };
    let shown = preview(&fs, "/r", &names(&["a"]), &[prefix], RenameOptions::default()).await.unwrap();
    assert_eq!(shown[0].issue, Some(RenameIssue::ExistsAlready));
    // It came after the preview, also where a chain leads to it: `a` goes back where it was.
    let made = |from: &str, to: &str| RenamePreview { from: from.into(), to: to.into(), issue: None };
    let done = apply(&fs, "/r", &[made("a", "b"), made("c", "a")], &Cancel::new()).await.unwrap();
    assert!(done[0].outcome.as_ref().is_err_and(|e| e.contains("put back")), "{done:?}");
    assert!(done[1].outcome.is_err(), "its new name is taken again");
    assert_eq!((fs.get("/r/a").unwrap(), fs.get("/r/c").unwrap()), (b"1".to_vec(), b"2".to_vec()));
    assert_eq!(fs.read_link("/r/b").await.unwrap(), "/nowhere");
    assert_eq!(fs.paths().len(), 4, "{:?}", fs.paths());
}

#[tokio::test]
async fn only_the_letter_case_changes_unless_another_entry_has_the_name() {
    let fs = MemFs::new("a");
    fs.ignore_case();
    fs.put("/r/a", b"1", 1);
    let made = [RenamePreview { from: "a".into(), to: "A".into(), issue: None }];
    assert!(apply(&fs, "/r", &made, &Cancel::new()).await.unwrap()[0].outcome.is_ok());
    assert_eq!(fs.get("/r/A").unwrap(), b"1");
    // One folder in which letter case counts after all.
    fs.put("/r/a", b"2", 1);
    assert!(apply(&fs, "/r", &made, &Cancel::new()).await.unwrap()[0].outcome.is_err());
    assert_eq!((fs.get("/r/a").unwrap(), fs.get("/r/A").unwrap()), (b"2".to_vec(), b"1".to_vec()));
}

#[test]
fn setting_permissions_ends_the_special_bits_it_does_not_name() {
    let change = PermissionChange::parse("u=rw").unwrap();
    assert_eq!(change.files.apply(Some(0o6755)), Some(0o2655), "no longer setuid");
    assert_eq!(change.folders.apply(Some(0o6755)), Some(0o6655), "a folder keeps it, as with chmod");
    let named = PermissionChange::parse("u=rws").unwrap();
    assert_eq!(named.files.apply(Some(0o755)), Some(0o4655));
    assert_eq!(named.folders.apply(Some(0o755)), Some(0o4655));
    let group = PermissionChange::parse("g=s").unwrap();
    assert_eq!(group.folders.apply(Some(0o2755)), Some(0o2705));
}

#[tokio::test]
async fn what_is_left_alone_needs_no_known_permissions() {
    let fs = MemFs::new("a");
    fs.put("/w/a", b"1", 1);
    fs.hide_modes();
    let cancel = Cancel::new();
    let change = PermissionChange { files: ModeChange::Keep, folders: ModeChange::add(0o100) };
    let shown = preview_permissions(&fs, "/w", &change, true, &cancel).await.unwrap();
    assert_eq!((shown.unchanged, shown.unknown), (1, 1));
    let report = apply_permissions(&fs, "/w", &change, true, &cancel, &mut |_| {}).await.unwrap();
    assert_eq!((report.unchanged, report.failed_total), (1, 1));
}

#[tokio::test]
async fn folders_that_could_not_be_read_are_told_also_when_cancelled() {
    let fs = MemFs::new("a");
    for path in ["/w/b/1", "/w/b/2", "/w/z-closed/3"] {
        fs.put(path, b"1", 1);
    }
    fs.refuse_list("/w/z-closed");
    let cancel = Cancel::new();
    let change = PermissionChange::parse("600").unwrap();
    let report =
        apply_permissions(&fs, "/w", &change, true, &cancel, &mut |_| cancel.cancel()).await.unwrap();
    assert!(report.cancelled);
    assert_eq!((report.changed, report.problems.total), (1, 1), "{report:?}");
}
