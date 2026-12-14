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
    assert_eq!(paths, ["keep.rs"], "only .rs files, nothing in target, nothing hidden");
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
    assert_eq!(at, [("/l/changed.txt", "/r/changed.txt", "ask"), ("/l/new.txt", "/r/new.txt", "skip")]);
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
        crate::transfer::queue::ConflictPolicy::Ask => "ask",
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

fn different() -> PlanRules {
    PlanRules { replace: ReplaceRule::IfDifferent, include_unverified: true, ..PlanRules::default() }
}

fn requests(p: &Plan, l: &Arc<MemFs>, r: &Arc<MemFs>) -> Vec<PlannedTransfer> {
    p.requests(l.clone(), "/l", r.clone(), "/r", true)
}

#[tokio::test]
async fn a_filtered_folder_is_copied_by_what_was_compared_only() {
    let (l, r) = places();
    folders(&l, &r).await;
    for file in ["only/keep.rs", "only/notes.txt", "only/deep/er/more.rs", "only/texts/a.txt"] {
        l.put(&format!("/l/{file}"), b"x", 1);
    }
    let filter = crate::transfer::pattern::Filter::new(&["*.rs".into()], &[], false).unwrap();
    let (found, _) = run(&l, &r, &CompareOptions { filter, ..CompareOptions::default() }).await;
    let p = plan(&found, &PlanRules::default());
    let from: Vec<String> = requests(&p, &l, &r).into_iter().map(|t| t.request.from_path).collect();
    assert_eq!(from, ["/l/only/deep/er/more.rs", "/l/only/keep.rs"], "never the whole folder");
    let make: Vec<String> = p.folders_to_make().into_iter().map(|f| f.2).collect();
    assert_eq!(make, ["only", "only/deep", "only/deep/er"], "and no folder that holds nothing wanted");
    // With nothing left out it stays one copy of the whole folder.
    let p = plan(&run(&l, &r, &CompareOptions::default()).await.0, &PlanRules::default());
    assert_eq!(p.operations.len(), 1);
    assert!(p.operations[0].folder && p.folders_to_make().is_empty());
}

#[tokio::test]
async fn links_are_never_offered_as_files() {
    let (l, r) = places();
    folders(&l, &r).await;
    l.put("/l/target", b"x", 1);
    r.put("/r/target", b"x", 1);
    l.mkdir("/elsewhere").await.unwrap();
    l.link("/l/lone", "/l/target");
    l.link("/l/up", "/elsewhere");
    l.link("/l/in/side", "/l/target");
    l.link("/l/two", "/l/target");
    r.link("/r/two", "/r/other");
    let links = |symlinks| CompareOptions { symlinks, ..CompareOptions::default() };
    for policy in [SymlinkPolicy::Skip, SymlinkPolicy::AsLinks] {
        let p = plan(&run(&l, &r, &links(policy)).await.0, &different());
        assert!(requests(&p, &l, &r).is_empty(), "{policy:?}: {:?}", p.operations);
    }
    let p = plan(&run(&l, &r, &links(SymlinkPolicy::AsLinks)).await.0, &different());
    assert!(p.conflicts.iter().any(|c| c.path == "lone" && c.problem == Problem::LinkNotCopied));
    // Followed, a link to a file is that file; one to a folder is still not offered.
    let (found, _) = run(&l, &r, &links(SymlinkPolicy::FollowFiles)).await;
    assert_eq!(status_of(&found, "lone").status, Status::LeftOnly);
    assert_eq!(status_of(&found, "up").status, Status::Unverified);
    let p = plan(&found, &different());
    let paths: Vec<&str> = p.operations.iter().map(|o| o.path.as_str()).collect();
    assert!(paths.contains(&"lone") && !paths.contains(&"up"), "{paths:?}");
}

#[tokio::test]
async fn folders_not_gone_into_are_not_offered_as_files() {
    let (l, r) = places();
    l.put("/l/d/a", b"x", 1);
    r.put("/r/d/b", b"x", 1);
    let flat = CompareOptions { recursive: false, ..CompareOptions::default() };
    let p = plan(&run(&l, &r, &flat).await.0, &different());
    assert!(p.operations.is_empty());
    assert_eq!(p.conflicts[0].problem, Problem::NotCompared);
}

#[tokio::test]
async fn a_one_sided_folder_not_looked_into_is_never_copied_whole() {
    let (l, r) = places();
    folders(&l, &r).await;
    l.put("/l/only/secret", b"1", 1);
    l.refuse_list("/l/only");
    let opts = CompareOptions { look_into_one_sided: false, ..CompareOptions::default() };
    let (found, summary) = run(&l, &r, &opts).await;
    let only = status_of(&found, "only");
    assert_eq!((only.status, only.contents, only.split), (Status::LeftOnly, None, true));
    assert_eq!((found.len(), summary.entries), (1, 1));
    let p = plan(&found, &PlanRules::default());
    assert!(p.operations.iter().all(|o| o.action == Action::MakeFolderRight), "{:?}", p.operations);
}

#[tokio::test]
async fn each_side_keeps_its_own_spelling() {
    let (l, r) = places();
    l.put("/l/Docs/Read.me", b"newer!", 500);
    r.put("/r/docs/READ.ME", b"old", 100);
    l.put("/l/Docs/new", b"n", 1);
    let any_case = CompareOptions { case: CaseMode::Insensitive, ..CompareOptions::default() };
    let (found, _) = run(&l, &r, &any_case).await;
    assert_eq!(status_of(&found, "Docs/Read.me").right_path, "docs/READ.ME");
    let p = plan(&found, &PlanRules::default());
    let at: Vec<(String, String)> =
        requests(&p, &l, &r).into_iter().map(|t| (t.request.from_path, t.request.to_path)).collect();
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        at,
        [pair("/l/Docs/Read.me", "/r/docs/READ.ME"), pair("/l/Docs/new", "/r/docs/new")],
        "the file that was shown is the one replaced"
    );
}

#[tokio::test]
async fn many_names_that_fold_together_make_short_messages() {
    let (l, r) = places();
    folders(&l, &r).await;
    for n in 0..512u32 {
        let name: String = "abcdefghi"
            .chars()
            .enumerate()
            .map(|(i, c)| if n >> i & 1 == 1 { c.to_ascii_uppercase() } else { c })
            .collect();
        l.put(&format!("/l/{name}"), b"x", 1);
    }
    let any_case = CompareOptions { case: CaseMode::Insensitive, ..CompareOptions::default() };
    let (found, _) = run(&l, &r, &any_case).await;
    assert_eq!(found.iter().filter(|e| e.case_collision).count(), 512);
    assert!(found.iter().all(|e| e.detail.as_ref().is_some_and(|d| d.len() < 200)));
    assert!(plan(&found, &different()).operations.is_empty());
}

#[tokio::test]
async fn a_failed_read_leaves_neither_reader_open() {
    let (l, r) = places();
    let data = vec![7u8; CHUNK * 2];
    l.put("/l/f", &data, 1);
    r.put("/r/f", &data, 1);
    r.fail_reads_after(Some(CHUNK));
    for criteria in [
        Criteria { content: true, ..Criteria::default() },
        Criteria { checksum: true, ..Criteria::default() },
    ] {
        let opts = CompareOptions { criteria, ..CompareOptions::default() };
        assert_eq!(status_of(&run(&l, &r, &opts).await.0, "f").status, Status::ComparisonError);
        assert!(l.open_readers().is_empty() && r.open_readers().is_empty(), "{criteria:?}");
    }
}

#[tokio::test]
async fn cancelling_is_seen_between_the_files_of_one_folder_and_at_the_end() {
    let (l, r) = places();
    for i in 0..5 {
        l.put(&format!("/l/{i}"), b"x", 1);
        r.put(&format!("/r/{i}"), b"x", 1);
    }
    for at in [1, 5] {
        let (cancel, mut seen) = (Cancel::new(), 0);
        let stop = cancel.clone();
        let summary = compare_tree(&*l, "/l", &*r, "/r", &CompareOptions::default(), &cancel, &mut |_| {
            seen += 1;
            if seen == at {
                stop.cancel();
            }
        })
        .await
        .unwrap();
        assert_eq!((seen, summary.cancelled), (at, true));
    }
}

#[tokio::test]
async fn a_planned_copy_keeps_its_source_and_only_replaces_what_was_compared() {
    use crate::transfer::local::LocalFs;
    use crate::transfer::queue::{JobOptions, JobState, TransferQueue};
    use crate::transfer::testing::TempDir;
    let (a, b) = (TempDir::new(), TempDir::new());
    let (from, to) = (format!("{}/f", a.path()), format!("{}/f", b.path()));
    let fs: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
    let queue = TransferQueue::new(2, tokio::runtime::Handle::current());
    for changed in ["nothing", "destination", "source"] {
        std::fs::write(&to, b"old").unwrap();
        std::fs::write(&from, b"newer").unwrap();
        fs.set_modified(&from, 1_000_000_000).await.unwrap();
        fs.set_modified(&to, 1_000_000_000).await.unwrap();
        let opts = CompareOptions::default();
        let (found, _) = compare(&*fs, &a.path(), &*fs, &b.path(), &opts, &Cancel::new()).await.unwrap();
        let p = plan(&found, &different());
        assert!(!p.operations[0].asks, "this computer can tell one version from another");
        let planned = p.requests(fs.clone(), &a.path(), fs.clone(), &b.path(), true).remove(0);
        // A same-size edit with an explicit date, independent of how often the filesystem clock ticks.
        let edit = match changed {
            "destination" => Some((&to, "odd")),
            "source" => Some((&from, "older")),
            _ => None,
        };
        if let Some((path, bytes)) = edit {
            std::fs::write(path, bytes).unwrap();
            fs.set_modified(path, 1_000_000_010).await.unwrap();
        }
        let options = planned.options(JobOptions { move_source: true, ..JobOptions::default() });
        let id = queue.add_with(planned.request, options);
        let start = std::time::Instant::now();
        let state = loop {
            let s = queue.status(id).unwrap().state;
            assert!(start.elapsed() < std::time::Duration::from_secs(20), "{changed}: {s:?}");
            if s.is_over() {
                break s;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        };
        assert!(std::path::Path::new(&from).exists(), "a plan never moves");
        let now = std::fs::read(&to).unwrap();
        match changed {
            "nothing" => assert_eq!((state, now.as_slice()), (JobState::Completed, &b"newer"[..])),
            "destination" => assert_eq!((state, now.as_slice()), (JobState::Failed, &b"odd"[..])),
            _ => assert_eq!((state, now.as_slice()), (JobState::Failed, &b"old"[..])),
        }
    }
}
