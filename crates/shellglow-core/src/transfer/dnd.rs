// SPDX-License-Identifier: GPL-3.0-only
//! The transfer side of drag and drop: what is being dragged, described without reading it, and turned into
//! transfers only once the person has dropped it somewhere (`docs/transfer/drag-and-drop.md`).
//!
//! Nothing here touches the clipboard, the window or input: the front end tells what was dragged and where it
//! was dropped. Folders are never walked and files never fetched before the drop; the queue walks a dropped
//! folder when it runs.

use crate::fs::{EntryKind, FileSystem, join, parent};
use crate::transfer::local::{LocalFs, native, with_slashes};
use crate::transfer::queue::{ConflictPolicy, JobOptions, TransferRequest};
use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a drag started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragOrigin {
    /// Another program: Windows Explorer or a Linux file manager, which give paths on this computer.
    ExternalFiles,
    /// A file pane of this Shellglow window.
    Pane { tab: String, pane: String },
    /// Another connection's files.
    RemoteConnection { label: String },
}

/// One thing being dragged.
#[derive(Clone)]
pub struct DragItem {
    pub place: Arc<dyn FileSystem>,
    pub path: String,
    pub kind: EntryKind,
    /// When already known; folders have none.
    pub size: Option<u64>,
}

/// Everything being dragged, from one place.
#[derive(Clone)]
pub struct DragPayload {
    pub origin: DragOrigin,
    pub items: Vec<DragItem>,
}

/// A file or folder as it is shown while it is dragged, before anything is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualFile {
    pub name: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
}

/// The folder something was dropped on.
#[derive(Clone)]
pub struct DropTarget {
    pub place: Arc<dyn FileSystem>,
    pub folder: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropMode {
    Copy,
    /// Copy, and remove each source only once its copy is complete (the queue's move).
    Move,
}

/// Choices for a drop.
#[derive(Clone, Copy, Debug)]
pub struct DropOptions {
    pub policy: ConflictPolicy,
    pub preserve_dates: bool,
    /// Whether policy lets files from other programs in (`transfer.allow_external_drag`).
    pub allow_external: bool,
    pub mode: DropMode,
}

/// The transfers a drop becomes: one for each dragged item, a folder copied whole by the queue.
pub struct DropPlan {
    pub requests: Vec<TransferRequest>,
    /// The sources go once their copies are complete.
    pub move_sources: bool,
    /// They came from another program.
    pub external: bool,
}

impl DropPlan {
    /// What the queue needs with each request: `base`, and a move when that was asked for.
    pub fn options(&self, base: JobOptions) -> JobOptions {
        JobOptions { move_source: self.move_sources, ..base }
    }
}

/// What the operating system asks for when something dragged out of Shellglow is dropped in another program:
/// the files, fetched into `local_folder` only then.
pub struct ExportRequest {
    pub items: Vec<DragItem>,
    pub local_folder: PathBuf,
}

/// A path of this computer as Shellglow writes it: `/` between names, `C:/…` on Windows. On Unix a name may have
/// a backslash in it, which stays.
fn shellglow_path(path: &Path) -> Result<String> {
    let text =
        path.to_str().ok_or_else(|| Error::Invalid(format!("{} is not valid text", path.display())))?;
    let text = with_slashes(text);
    match native(&text)? {
        Some(_) => Ok(text),
        None => Err(Error::Invalid("the list of drives can't be dragged".into())),
    }
}

/// The last name of a path, which must be a plain one.
fn name_of(path: &str) -> Result<&str> {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    if name.is_empty() || name == "." || name == ".." || name.ends_with(':') {
        return Err(Error::Invalid(format!("{path} can't be dropped as one item")));
    }
    Ok(name)
}

fn same_place(a: &Arc<dyn FileSystem>, b: &Arc<dyn FileSystem>) -> bool {
    Arc::ptr_eq(a, b) || (a.is_this_computer() && b.is_this_computer()) || a.identity() == b.identity()
}

impl DragPayload {
    /// Paths a file manager gave, as files of this computer. Each is looked at once; nothing is read.
    pub async fn from_local_paths(paths: Vec<PathBuf>) -> Result<Self> {
        let place: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
        let mut items = Vec::with_capacity(paths.len());
        for path in paths {
            let path = shellglow_path(&path)?;
            let e = place.stat(&path).await?;
            let size = (e.kind != EntryKind::Folder).then_some(e.size);
            items.push(DragItem { place: place.clone(), path, kind: e.kind, size });
        }
        Ok(Self { origin: DragOrigin::ExternalFiles, items })
    }
}

/// How the dragged items look, for the drag image and the drop's question. At most one look at each item whose
/// kind or size is not known; folders are not walked and nothing is read.
pub async fn describe(payload: &DragPayload) -> Result<Vec<VirtualFile>> {
    let mut out = Vec::with_capacity(payload.items.len());
    for item in &payload.items {
        let name = name_of(&item.path)?.to_string();
        let (kind, size) = match (item.kind, item.size) {
            (EntryKind::Folder, _) => (EntryKind::Folder, None),
            (kind, Some(size)) => (kind, Some(size)),
            _ => {
                let e = item.place.stat(&item.path).await?;
                (e.kind, (e.kind != EntryKind::Folder).then_some(e.size))
            }
        };
        out.push(VirtualFile { name, kind, size });
    }
    Ok(out)
}

/// The transfers for a drop on `target`, made only now that the destination is known. Nothing is read or
/// written here.
pub fn prepare_drop(payload: &DragPayload, target: &DropTarget, options: DropOptions) -> Result<DropPlan> {
    let external = payload.origin == DragOrigin::ExternalFiles;
    if external && !options.allow_external {
        return Err(Error::Denied("files from other programs can't be dropped here".into()));
    }
    if payload.items.is_empty() {
        return Err(Error::Invalid("nothing was dropped".into()));
    }
    // Without a `/` at the end, the root left as `/`, and in one case where the place ignores case.
    let fold = |p: &str| {
        let p = match p.trim_end_matches('/') {
            "" => "/",
            p => p,
        };
        if target.place.ignores_case() { p.to_lowercase() } else { p.to_string() }
    };
    let folder = fold(&target.folder);
    let mut requests = Vec::with_capacity(payload.items.len());
    for item in &payload.items {
        let name = name_of(&item.path)?;
        if same_place(&item.place, &target.place) {
            let from = fold(&item.path);
            if item.kind == EntryKind::Folder && format!("{folder}/").starts_with(&format!("{from}/")) {
                return Err(Error::Invalid(format!("{name} can't be dropped into itself")));
            }
            if options.mode == DropMode::Move && fold(&parent(&item.path)) == folder {
                return Err(Error::Invalid(format!("{name} is already in that folder")));
            }
        }
        requests.push(TransferRequest {
            from: item.place.clone(),
            from_path: item.path.clone(),
            to: target.place.clone(),
            to_path: join(&target.folder, name),
            policy: options.policy,
            preserve_dates: options.preserve_dates,
        });
    }
    Ok(DropPlan { requests, move_sources: options.mode == DropMode::Move, external })
}

/// The transfers that fetch dragged-out items into a folder of this computer, made when the operating system
/// asks for their contents. A file already there is never replaced: the copy gets a free name.
pub fn export_requests(request: &ExportRequest) -> Result<Vec<TransferRequest>> {
    let folder = shellglow_path(&request.local_folder)?;
    let local: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
    request
        .items
        .iter()
        .map(|item| {
            Ok(TransferRequest {
                from: item.place.clone(),
                from_path: item.path.clone(),
                to: local.clone(),
                to_path: join(&folder, name_of(&item.path)?),
                policy: ConflictPolicy::Rename,
                preserve_dates: true,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::testing::{MemFs, TempDir};

    fn options(mode: DropMode, allow_external: bool) -> DropOptions {
        DropOptions { policy: ConflictPolicy::Ask, preserve_dates: true, allow_external, mode }
    }

    fn item(place: &Arc<dyn FileSystem>, path: &str, kind: EntryKind) -> DragItem {
        DragItem { place: place.clone(), path: path.into(), kind, size: None }
    }

    #[tokio::test]
    async fn paths_from_a_file_manager_become_local_items() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("a.txt"), b"hello").unwrap();
        std::fs::create_dir(dir.0.join("sub")).unwrap();
        let payload =
            DragPayload::from_local_paths(vec![dir.0.join("a.txt"), dir.0.join("sub")]).await.unwrap();
        assert_eq!(payload.origin, DragOrigin::ExternalFiles);
        assert_eq!(payload.items[0].path, join(&dir.path(), "a.txt"));
        assert!(!payload.items[0].path.contains('\\'));
        let seen = describe(&payload).await.unwrap();
        assert_eq!(
            seen,
            [
                VirtualFile { name: "a.txt".into(), kind: EntryKind::File, size: Some(5) },
                VirtualFile { name: "sub".into(), kind: EntryKind::Folder, size: None },
            ]
        );
        assert!(DragPayload::from_local_paths(vec![dir.0.join("missing")]).await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_backslash_in_a_unix_name_stays() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(r"a\b.txt"), b"hello").unwrap();
        let payload = DragPayload::from_local_paths(vec![dir.0.join(r"a\b.txt")]).await.unwrap();
        assert!(payload.items[0].path.ends_with(r"/a\b.txt"));
        let fs: Arc<dyn FileSystem> = Arc::new(MemFs::new("server"));
        let request = ExportRequest {
            items: vec![item(&fs, "/logs/app.log", EntryKind::File)],
            local_folder: dir.0.join(r"out\put"),
        };
        assert!(export_requests(&request).unwrap()[0].to_path.ends_with(r"/out\put/app.log"));
    }

    #[tokio::test]
    async fn describing_never_reads_contents_or_walks_folders() {
        let memory = Arc::new(MemFs::new("server"));
        memory.put("/d/inside/deep.bin", &[1; 1000], 1);
        memory.put("/f.bin", &[2; 300], 1);
        let fs: Arc<dyn FileSystem> = memory.clone();
        let payload = DragPayload {
            origin: DragOrigin::RemoteConnection { label: "server".into() },
            items: vec![item(&fs, "/d", EntryKind::Folder), item(&fs, "/f.bin", EntryKind::File)],
        };
        let seen = describe(&payload).await.unwrap();
        assert_eq!(seen[0], VirtualFile { name: "d".into(), kind: EntryKind::Folder, size: None });
        assert_eq!(seen[1].size, Some(300));
        assert_eq!(memory.most_active_reads(), 0, "nothing was read");
    }

    #[test]
    fn a_drop_becomes_one_request_for_each_item_in_the_folder_dropped_on() {
        let (here, there): (Arc<dyn FileSystem>, Arc<dyn FileSystem>) =
            (Arc::new(MemFs::new("a")), Arc::new(MemFs::new("b")));
        let payload = DragPayload {
            origin: DragOrigin::Pane { tab: "1".into(), pane: "left".into() },
            items: vec![
                item(&here, "/src/x.txt", EntryKind::File),
                item(&here, "/src/dir/", EntryKind::Folder),
            ],
        };
        let target = DropTarget { place: there, folder: "/dst/".into() };
        let plan = prepare_drop(&payload, &target, options(DropMode::Move, false)).unwrap();
        let to: Vec<&str> = plan.requests.iter().map(|r| r.to_path.as_str()).collect();
        assert_eq!(to, ["/dst/x.txt", "/dst/dir"]);
        assert!(plan.move_sources && !plan.external);
        assert_eq!(plan.requests[0].policy, ConflictPolicy::Ask);
    }

    #[test]
    fn a_folder_is_not_dropped_into_itself_and_a_move_onto_its_own_folder_is_refused() {
        let fs: Arc<dyn FileSystem> = Arc::new(MemFs::new("a"));
        let other: Arc<dyn FileSystem> = Arc::new(MemFs::new("a").same_files_as("same server again"));
        let payload = DragPayload {
            origin: DragOrigin::Pane { tab: "1".into(), pane: "left".into() },
            items: vec![item(&fs, "/src", EntryKind::Folder)],
        };
        for (place, folder) in [(&fs, "/src"), (&fs, "/src/inner"), (&other, "/src/inner")] {
            let target = DropTarget { place: place.clone(), folder: folder.into() };
            assert!(prepare_drop(&payload, &target, options(DropMode::Copy, true)).is_err(), "{folder}");
        }
        let beside = DropTarget { place: fs.clone(), folder: "/src2".into() };
        assert!(prepare_drop(&payload, &beside, options(DropMode::Copy, true)).is_ok());
        let home = DropTarget { place: fs, folder: "/".into() };
        assert!(prepare_drop(&payload, &home, options(DropMode::Move, true)).is_err());
        assert!(prepare_drop(&payload, &home, options(DropMode::Copy, true)).is_ok());
    }

    #[test]
    fn files_from_other_programs_follow_policy() {
        let local: Arc<dyn FileSystem> = Arc::new(LocalFs::new());
        let there: Arc<dyn FileSystem> = Arc::new(MemFs::new("server"));
        let payload = DragPayload {
            origin: DragOrigin::ExternalFiles,
            items: vec![item(&local, "/tmp/a", EntryKind::File)],
        };
        let target = DropTarget { place: there, folder: "/up".into() };
        let refused = prepare_drop(&payload, &target, options(DropMode::Copy, false));
        assert!(matches!(refused, Err(Error::Denied(_))));
        let plan = prepare_drop(&payload, &target, options(DropMode::Copy, true)).unwrap();
        assert!(plan.external);
        let empty = DragPayload { origin: DragOrigin::ExternalFiles, items: Vec::new() };
        assert!(prepare_drop(&empty, &target, options(DropMode::Copy, true)).is_err());
    }

    #[test]
    fn dragged_out_items_are_fetched_into_the_folder_asked_for() {
        let dir = TempDir::new();
        let fs: Arc<dyn FileSystem> = Arc::new(MemFs::new("server"));
        let request = ExportRequest {
            items: vec![item(&fs, "/logs/app.log", EntryKind::File)],
            local_folder: dir.0.clone(),
        };
        let requests = export_requests(&request).unwrap();
        assert_eq!(requests[0].to_path, join(&dir.path(), "app.log"));
        assert!(requests[0].to.is_this_computer());
        assert_eq!(requests[0].policy, ConflictPolicy::Rename);
        let bad =
            ExportRequest { items: vec![item(&fs, "/", EntryKind::Folder)], local_folder: dir.0.clone() };
        assert!(export_requests(&bad).is_err());
    }
}
