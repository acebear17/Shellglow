// SPDX-License-Identifier: GPL-3.0-only
//! Comparing folders and planning copies, over in-memory places.

use super::*;
use crate::transfer::testing::MemFs;
use std::sync::Arc;

fn places() -> (Arc<MemFs>, Arc<MemFs>) {
    (Arc::new(MemFs::new("left")), Arc::new(MemFs::new("right")))
}

async fn run(l: &MemFs, r: &MemFs, opts: &CompareOptions) -> (Vec<ComparedEntry>, Summary) {
    compare(l, "/l", r, "/r", opts, &Cancel::new()).await.unwrap()
}

fn status_of<'a>(found: &'a [ComparedEntry], path: &str) -> &'a ComparedEntry {
    found.iter().find(|e| e.path == path).unwrap_or_else(|| panic!("{path} not reported"))
}

async fn folders(l: &MemFs, r: &MemFs) {
    l.mkdir("/l").await.unwrap();
    r.mkdir("/r").await.unwrap();
}

#[tokio::test]
async fn identical_trees_are_identical_by_size_and_date() {
    let (l, r) = places();
    for (fs, root) in [(&l, "/l"), (&r, "/r")] {
        fs.put(&format!("{root}/a.txt"), b"same", 100);
        fs.put(&format!("{root}/sub/b.txt"), b"also", 200);
    }
    let (found, summary) = run(&l, &r, &CompareOptions::default()).await;
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|e| e.status == Status::Identical && e.basis.size && e.basis.timestamp));
    assert_eq!(summary.count(Status::Identical), 2);
    assert_eq!(summary.differences(), 0);
    assert_eq!((summary.left_bytes, summary.right_bytes), (8, 8));
    assert!(!summary.cancelled);
}

#[tokio::test]
async fn one_sided_names_and_newer_files_with_tolerance() {
    let (l, r) = places();
    l.put("/l/only-left.txt", b"x", 1);
    r.put("/r/only-right.txt", b"y", 1);
    l.put("/l/close.txt", b"abc", 100);
    r.put("/r/close.txt", b"abc", 102);
    l.put("/l/newer.txt", b"abcd", 500);
    r.put("/r/newer.txt", b"abc", 100);
    r.put("/r/later.txt", b"new", 900);
    l.put("/l/later.txt", b"old", 100);
    l.put("/l/folder/x", b"1", 1);
    let (found, _) = run(&l, &r, &CompareOptions::default()).await;
    assert_eq!(status_of(&found, "only-left.txt").status, Status::LeftOnly);
    assert_eq!(status_of(&found, "only-right.txt").status, Status::RightOnly);
    assert_eq!(status_of(&found, "close.txt").status, Status::Identical, "two seconds apart is one date");
    assert_eq!(status_of(&found, "newer.txt").status, Status::LeftNewer);
    assert_eq!(status_of(&found, "later.txt").status, Status::RightNewer);
    let folder = status_of(&found, "folder");
    assert_eq!((folder.status, folder.contents), (Status::LeftOnly, Some(1)));
    assert!(!found.iter().any(|e| e.path.starts_with("folder/")), "a one-sided folder is not walked");
}

#[tokio::test]
async fn contents_decide_when_asked_and_size_alone_proves_nothing() {
    let (l, r) = places();
    l.put("/l/f", b"aaaa", 100);
    r.put("/r/f", b"bbbb", 100);
    l.put("/l/g", b"same", 100);
    r.put("/r/g", b"same", 999);
    let (found, _) = run(&l, &r, &CompareOptions::default()).await;
    assert_eq!(status_of(&found, "f").status, Status::Identical, "same size and date, contents not read");
    for criteria in [
        Criteria { checksum: true, ..Criteria::default() },
        Criteria { content: true, ..Criteria::default() },
    ] {
        let opts = CompareOptions { criteria, ..CompareOptions::default() };
        let (found, _) = run(&l, &r, &opts).await;
        let f = status_of(&found, "f");
        assert_eq!(f.status, Status::DifferentContent);
        assert!(f.basis.checksum || f.basis.content);
        let g = status_of(&found, "g");
        assert_eq!(g.status, Status::Identical, "the bytes match, whatever the dates say");
    }
    let size_only = CompareOptions {
        criteria: Criteria { size: true, timestamp: false, checksum: false, content: false },
        ..CompareOptions::default()
    };
    let (found, _) = run(&l, &r, &size_only).await;
    assert_eq!(status_of(&found, "g").status, Status::Unverified);
    // No left readers kept open after comparing.
    assert!(l.open_readers().is_empty() && r.open_readers().is_empty());
}

#[tokio::test]
async fn large_files_differing_late_are_found_by_contents() {
    let (l, r) = places();
    let data: Vec<u8> = (0..700_000u32).map(|i| i as u8).collect();
    let mut other = data.clone();
    if let Some(b) = other.last_mut() {
        *b ^= 1;
    }
    l.put("/l/big", &data, 1);
    r.put("/r/big", &other, 1);
    for criteria in [
        Criteria { content: true, ..Criteria::default() },
        Criteria { checksum: true, ..Criteria::default() },
    ] {
        let opts = CompareOptions { criteria, ..CompareOptions::default() };
        assert_eq!(status_of(&run(&l, &r, &opts).await.0, "big").status, Status::DifferentContent);
    }
}

#[tokio::test]
async fn unicode_names_types_hidden_and_patterns() {
    let (l, r) = places();
    for (fs, root) in [(&l, "/l"), (&r, "/r")] {
        fs.put(&format!("{root}/日本語/ファイル.txt"), b"x", 1);
        fs.put(&format!("{root}/.hidden"), b"h", 1);
        fs.put(&format!("{root}/keep.rs"), b"k", 1);
        fs.put(&format!("{root}/target/out.rs"), b"o", 1);
    }
    l.put("/l/.secret", b"s", 1);
    l.put("/l/clash", b"file", 1);
    r.put("/r/clash/inner", b"folder", 1);
    let (found, _) = run(&l, &r, &CompareOptions::default()).await;
    assert_eq!(status_of(&found, "日本語/ファイル.txt").status, Status::Identical);
    assert_eq!(status_of(&found, "clash").status, Status::TypeMismatch);
    assert_eq!(status_of(&found, ".secret").status, Status::LeftOnly);
    let opts = CompareOptions {
        include_hidden: false,
        filter: crate::transfer::pattern::Filter::new(&["*.rs".into()], &["target".into()], false).unwrap(),
        ..CompareOptions::default()
    };
    let (found, _) = run(&l, &r, &opts).await;
    let paths: Vec<&str> = found.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, ["clash", "keep.rs"], "only .rs files, nothing in target, nothing hidden");
}

#[tokio::test]
async fn names_that_fold_together_are_reported_not_merged() {
    let (l, r) = places();
    l.put("/l/Readme", b"1", 1);
    l.put("/l/README", b"2", 1);
    r.put("/r/readme", b"1", 1);
    r.put("/r/Other", b"o", 1);
    l.put("/l/other", b"o", 1);
    let opts = CompareOptions { case: CaseMode::Insensitive, ..CompareOptions::default() };
    let (found, _) = run(&l, &r, &opts).await;
    let clashes: Vec<&ComparedEntry> = found.iter().filter(|e| e.case_collision).collect();
    assert_eq!(clashes.len(), 2);
    assert!(clashes.iter().all(|e| e.status == Status::ComparisonError && e.detail.is_some()));
    assert_eq!(status_of(&found, "other").status, Status::Identical, "one name each side is one name");
    // Case counts by default for places that keep it.
    let (found, _) = run(&l, &r, &CompareOptions::default()).await;
    assert!(found.iter().all(|e| !e.case_collision));
    assert_eq!(status_of(&found, "Other").status, Status::RightOnly);
}

#[tokio::test]
async fn empty_folders_are_reported_only_when_asked() {
    let (l, r) = places();
    folders(&l, &r).await;
    l.mkdir("/l/empty").await.unwrap();
    let (found, _) = run(&l, &r, &CompareOptions::default()).await;
    assert_eq!(
        (status_of(&found, "empty").status, status_of(&found, "empty").contents),
        (Status::LeftOnly, Some(0))
    );
    let opts = CompareOptions { empty_folders: false, ..CompareOptions::default() };
    assert!(run(&l, &r, &opts).await.0.is_empty());
}

#[tokio::test]
async fn thousands_of_small_files_are_compared_quickly() {
    let (l, r) = places();
    for i in 0..5000 {
        let folder = i % 50;
        l.put(&format!("/l/d{folder}/f{i}"), b"x", 1);
        r.put(&format!("/r/d{folder}/f{i}"), if i == 4321 { b"yy" } else { b"x" }, 1);
    }
    let started = std::time::Instant::now();
    let (found, summary) = run(&l, &r, &CompareOptions::default()).await;
    assert_eq!(found.len(), 5000);
    assert_eq!(summary.count(Status::DifferentContent), 1);
    assert_eq!(summary.folders, 51);
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

#[tokio::test]
async fn cancelling_stops_the_walk_and_keeps_what_was_found() {
    let (l, r) = places();
    for i in 0..20 {
        l.put(&format!("/l/d{i:02}/f"), b"x", 1);
        r.put(&format!("/r/d{i:02}/f"), b"x", 1);
    }
    let cancel = Cancel::new();
    let mut seen = 0;
    let stop = cancel.clone();
    let summary = compare_tree(&*l, "/l", &*r, "/r", &CompareOptions::default(), &cancel, &mut |_| {
        seen += 1;
        if seen == 3 {
            stop.cancel();
        }
    })
    .await
    .unwrap();
    assert!(summary.cancelled);
    assert_eq!(seen, 3);
    assert!(summary.folders < 21);
}

#[tokio::test]
async fn the_roots_must_be_folders() {
    let (l, r) = places();
    l.put("/l", b"file", 1);
    r.mkdir("/r").await.unwrap();
    assert!(compare(&*l, "/l", &*r, "/r", &CompareOptions::default(), &Cancel::new()).await.is_err());
}

async fn sample() -> (Arc<MemFs>, Arc<MemFs>, Vec<ComparedEntry>) {
    let (l, r) = places();
    folders(&l, &r).await;
    l.put("/l/new.txt", b"n", 1);
    r.put("/r/theirs.txt", b"t", 1);
    l.put("/l/changed.txt", b"newer!", 500);
    r.put("/r/changed.txt", b"old", 100);
    r.put("/r/fresher.txt", b"right", 900);
    l.put("/l/fresher.txt", b"left", 100);
    l.put("/l/dir/in", b"abc", 1);
    l.mkdir("/l/hollow").await.unwrap();
    l.put("/l/kind", b"f", 1);
    r.put("/r/kind/x", b"f", 1);
    let found = run(&l, &r, &CompareOptions::default()).await.0;
    (l, r, found)
}

#[tokio::test]
async fn a_plan_copies_and_never_removes() {
    let (_, _, found) = sample().await;
    for direction in [Direction::LeftToRight, Direction::RightToLeft, Direction::NewerWins] {
        for replace in [ReplaceRule::Never, ReplaceRule::IfNewer, ReplaceRule::IfDifferent] {
            let p = plan(&found, &PlanRules { direction, replace, include_unverified: true });
            // Every step copies or makes a folder; nothing in the plan's vocabulary removes.
            assert!(p.operations.iter().all(|o| !o.path.is_empty()));
            assert!(p.conflicts.iter().any(|c| c.path == "kind" && c.problem == Problem::TypeMismatch));
        }
    }
    let p = plan(&found, &PlanRules::default());
    let steps: Vec<(&str, Action, bool)> =
        p.operations.iter().map(|o| (o.path.as_str(), o.action, o.replaces)).collect();
    assert_eq!(
        steps,
        [
            ("changed.txt", Action::CopyToRight, true),
            ("dir", Action::CopyToRight, false),
            ("hollow", Action::MakeFolderRight, false),
            ("new.txt", Action::CopyToRight, false),
        ],
        "the newer file on the right is left alone, and theirs.txt stays where it is"
    );
    let preview = p.preview();
    assert_eq!((preview.copies_to_right, preview.folders_to_make, preview.unsized_folders), (3, 1, 1));
    assert_eq!(preview.bytes_to_right, 7);
    assert_eq!(p.replace_count, 1);
    let changed = &p.operations[0];
    assert_eq!(changed.expected_destination.as_ref().map(|v| v.size), Some(3));
    let both = plan(&found, &PlanRules { direction: Direction::NewerWins, ..PlanRules::default() });
    assert!(both.operations.iter().any(|o| o.path == "fresher.txt" && o.action == Action::CopyToLeft));
    assert!(both.operations.iter().any(|o| o.path == "theirs.txt" && o.action == Action::CopyToLeft));
}

#[tokio::test]
async fn a_selection_and_its_requests_point_at_the_right_places() {
    let (l, r, found) = sample().await;
    let p = plan(&found, &PlanRules::default());
    let picked = p.select(&[0, 3]);
    assert_eq!(picked.operations.iter().map(|o| o.id).collect::<Vec<_>>(), [0, 3]);
    assert_eq!((picked.file_count, picked.total_bytes, picked.replace_count), (2, 7, 1));
    let left: Arc<dyn FileSystem> = l.clone();
    let right: Arc<dyn FileSystem> = r.clone();
    let requests = picked.requests(left, "/l", right, "/r", true);
    let at: Vec<(&str, &str, ConflictPolicyName)> = requests
        .iter()
        .map(|t| (t.request.from_path.as_str(), t.request.to_path.as_str(), name(t)))
        .collect();
    assert_eq!(at, [("/l/changed.txt", "/r/changed.txt", "overwrite"), ("/l/new.txt", "/r/new.txt", "skip")]);
    assert_eq!(p.folders_to_make(), [(2, true, "hollow".to_string())]);
    let mut report = ExecutionReport::for_plan(&picked);
    report.record(0, OpOutcome::Done);
    report.record(3, OpOutcome::Failed("disk full".into()));
    assert_eq!(report.counts(), (1, 0, 1, 0));
}

type ConflictPolicyName = &'static str;
fn name(t: &PlannedTransfer) -> ConflictPolicyName {
    match t.request.policy {
        crate::transfer::queue::ConflictPolicy::Overwrite => "overwrite",
        crate::transfer::queue::ConflictPolicy::Skip => "skip",
        _ => "other",
    }
}

#[cfg(unix)]
#[tokio::test]
async fn links_follow_the_policy_on_this_computer() {
    use crate::transfer::local::LocalFs;
    use crate::transfer::testing::TempDir;
    let (a, b) = (TempDir::new(), TempDir::new());
    for dir in [&a, &b] {
        std::fs::write(format!("{}/real", dir.path()), b"data").unwrap();
        std::fs::create_dir(format!("{}/folder", dir.path())).unwrap();
        std::os::unix::fs::symlink("real", format!("{}/link", dir.path())).unwrap();
        std::os::unix::fs::symlink("folder", format!("{}/up", dir.path())).unwrap();
    }
    let fs = LocalFs::new();
    let as_links = CompareOptions { symlinks: SymlinkPolicy::AsLinks, ..CompareOptions::default() };
    let (found, _) = compare(&fs, &a.path(), &fs, &b.path(), &as_links, &Cancel::new()).await.unwrap();
    let link = status_of(&found, "link");
    assert_eq!((link.status, link.basis.link_target), (Status::Identical, true));
    let follow = CompareOptions { symlinks: SymlinkPolicy::FollowFiles, ..CompareOptions::default() };
    let (found, _) = compare(&fs, &a.path(), &fs, &b.path(), &follow, &Cancel::new()).await.unwrap();
    assert_eq!(status_of(&found, "up").status, Status::Unverified, "a link to a folder is not followed");
    let skip = CompareOptions::default();
    let (found, _) = compare(&fs, &a.path(), &fs, &b.path(), &skip, &Cancel::new()).await.unwrap();
    assert!(!found.iter().any(|e| e.path == "link" || e.path == "up"));
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_an_error_and_unfinished_ones_are_not_compared() {
    let (l, r) = places();
    l.put("/l/f", b"abcdef", 1);
    r.put("/r/f", b"abcdef", 1);
    let opts = CompareOptions {
        criteria: Criteria { checksum: true, ..Criteria::default() },
        ..CompareOptions::default()
    };
    r.fail_reads_after(Some(3));
    let (found, _) = run(&l, &r, &opts).await;
    let f = status_of(&found, "f");
    assert_eq!(f.status, Status::ComparisonError);
    assert!(f.detail.as_ref().is_some_and(|d| d.contains("connection")));
    r.fail_reads_after(None);
    // A file still being written on the right is not there yet, as every real place shows it.
    r.stage_writes();
    let fs: &dyn FileSystem = &*r;
    fs.write("/r/half", 0, b"part").await.unwrap();
    assert!(r.has_partial("/r/half"));
    let (found, _) = run(&l, &r, &opts).await;
    assert!(!found.iter().any(|e| e.path.contains("half")));
}
