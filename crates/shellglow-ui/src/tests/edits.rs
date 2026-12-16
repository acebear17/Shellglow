// SPDX-License-Identifier: GPL-3.0-only
//! UI regression tests for external editing visibility, conflict resolution dialog, folder menu gating,
//! vault lock behaviour and quit protection.

use super::world;
use crate::Api;
use crate::quit::Activity;
use shellglow_core::fs::{Entry, EntryKind};
use shellglow_core::tools::Cancel;
use shellglow_core::transfer::queue::EditState;
use slint::{ComponentHandle, Model};
use std::path::PathBuf;
use std::time::Duration;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sy-edits-{}", shellglow_core::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn at(&self, path: &str) -> String {
        self.0.join(path).to_string_lossy().replace('\\', "/")
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn edit_action_is_hidden_for_folders_and_enabled_for_single_files() {
    let w = world();
    let entries = vec![
        Entry {
            name: "docs".into(),
            kind: EntryKind::Folder,
            size: 0,
            modified: Some(10),
            mode: None,
            owner: None,
        },
        Entry {
            name: "readme.md".into(),
            kind: EntryKind::File,
            size: 42,
            modified: Some(10),
            mode: None,
            owner: None,
        },
    ];
    {
        let mut st = w.ui.state.borrow_mut();
        let side = st.sides.entry(0).or_default();
        side.path = "/tmp".into();
        side.files = entries;
    }
    w.ui.show_side(0);

    // Select folder (index 0 in sorted list): can_edit must be false and menu omits "edit".
    w.ui.file_pick(0, 0, false, false);
    assert!(!w.ui.app.global::<Api>().get_left().can_edit);
    w.ui.file_menu(0);
    let menu_items: Vec<String> =
        w.ui.app.global::<Api>().get_menu().iter().map(|i| i.id.to_string()).collect();
    assert!(!menu_items.iter().any(|id| id == "edit"), "folder menu must not offer Edit: {menu_items:?}");

    // Select file (index 1 in sorted list): can_edit must be true and menu includes "edit".
    w.ui.file_pick(0, 1, false, false);
    assert!(w.ui.app.global::<Api>().get_left().can_edit);
    w.ui.file_menu(0);
    let menu_items: Vec<String> =
        w.ui.app.global::<Api>().get_menu().iter().map(|i| i.id.to_string()).collect();
    assert!(menu_items.iter().any(|id| id == "edit"), "file menu must offer Edit: {menu_items:?}");
}

#[test]
fn open_edits_panel_and_conflict_dialog_reflect_core_state_and_lock() {
    let w = world();
    let dir = Folder::new();
    std::fs::write(dir.0.join("app.conf"), "v1").unwrap();
    w.ui.core.edit_manager.set_poll_interval_for_test(Duration::from_millis(15));

    let info = w
        ._rt
        .block_on(w.ui.core.edit_manager.open(
            w.ui.core.local_files(),
            &dir.at("app.conf"),
            "prod-web",
            None,
            &Cancel::new(),
        ))
        .unwrap();
    w.ui.refresh_edits();

    let rows: Vec<_> = w.ui.app.global::<Api>().get_edits().iter().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name.as_str(), "app.conf");
    assert_eq!(rows[0].place.as_str(), "prod-web");
    assert!(!rows[0].can_resolve);

    // Modify both remote and local to trigger conflict
    std::fs::write(dir.0.join("app.conf"), "remote-v2-changed").unwrap();
    std::fs::write(&info.local_path, "local-v2-different-len").unwrap();

    // Wait for conflict state
    for _ in 0..200 {
        if w.ui.core.edit_manager.get(&info.id).is_some_and(|e| matches!(e.state, EditState::Conflict(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    w.ui.refresh_edits();
    let rows: Vec<_> = w.ui.app.global::<Api>().get_edits().iter().collect();
    assert_eq!(rows[0].state, 3);
    assert!(rows[0].can_resolve);
    assert!(rows[0].unsent);
    // Quitting must notice the unsent conflicted edit!
    assert_eq!(w.ui.activity(), Activity { edits: 1, ..Default::default() });

    // Opening conflict dialog populates Api.edit_conflict
    w.ui.edit_action(&info.id, "resolve");
    let dialog = w.ui.app.global::<Api>().get_edit_conflict();
    assert!(dialog.open);
    assert_eq!(dialog.id.as_str(), info.id);
    assert_eq!(dialog.name.as_str(), "app.conf");
    assert!(!dialog.deleted);

    // Vault lock closes the conflict dialog cleanly
    w.ui.cover(true);
    assert!(!w.ui.app.global::<Api>().get_edit_conflict().open);
    w.ui.cover(false);

    // Reopen and cancel leaves conflict open in the edits list
    w.ui.edit_action(&info.id, "resolve");
    assert!(w.ui.app.global::<Api>().get_edit_conflict().open);
    w.ui.edit_resolve(&info.id, "cancel");
    assert!(!w.ui.app.global::<Api>().get_edit_conflict().open);
    assert_eq!(w.ui.activity(), Activity { edits: 1, ..Default::default() });

    // Clean up
    w._rt.block_on(w.ui.core.edit_manager.finish(&info.id, true)).unwrap();
    w.ui.refresh_edits();
    assert_eq!(w.ui.app.global::<Api>().get_edits().row_count(), 0);
    assert!(w.ui.closing_loses_nothing());
}

#[cfg(windows)]
#[test]
fn windows_unc_share_path_is_preserved_by_local_native() {
    let p = shellglow_core::transfer::local::native("//server/share/file.txt").unwrap().unwrap();
    let s = p.to_string_lossy();
    assert!(s.starts_with(r"\\server\share") || s.starts_with("//server/share"), "got {s}");
}
