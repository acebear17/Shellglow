// SPDX-License-Identifier: GPL-3.0-only
//! Putting hosts into groups through the engine.
// Test helpers may panic: a failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use shellglow_core::Error;
use shellglow_core::access::SystemClock;
use shellglow_core::engine::{Core, Parts};
use shellglow_core::model::{Group, Host, Options};
use shellglow_core::secrets::MemoryKeychain;
use shellglow_core::session::net::Tcp;
use shellglow_core::store::Store;
use std::sync::Arc;

fn core(rt: &tokio::runtime::Runtime) -> Arc<Core> {
    let root = std::env::temp_dir().join(format!("sy-groups-{}", shellglow_core::model::new_id()));
    Core::new(Parts {
        store: Store::memory().unwrap(),
        policy: Default::default(),
        keychain: Arc::new(MemoryKeychain::new()),
        vault: shellglow_core::secrets::VaultPlace::pretend(root.join("vault")),
        runner: Arc::new(shellglow_core::secrets::NoRunner),
        dialer: Arc::new(Tcp::default()),
        clock: Arc::new(SystemClock::new()),
        profile: root.join("profile"),
        claims: None,
        tell: Arc::new(|_| {}),
        runtime: rt.handle().clone(),
        web: None,
        passbolt: None,
        keepassxc: None,
        knock: None,
    })
    .unwrap()
}

#[test]
fn a_host_is_not_saved_into_a_group_that_does_not_exist() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let h = Host {
        label: "web".into(),
        address: "web.example".into(),
        group: Some("gone".into()),
        ..Default::default()
    };
    assert!(matches!(core.save_host(h), Err(Error::NotFound(w)) if w == "that group"));
    assert!(core.hosts().is_empty());
}

#[test]
fn an_edit_of_a_removed_host_or_group_makes_nothing() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let h = Host { label: "web".into(), address: "web.example".into(), ..Default::default() };
    let id = core.save_host(h).unwrap();
    let h = Host { label: "renamed".into(), ..core.host(&id).unwrap() };
    let (same, change) = core.edit_host_undoable(h.clone()).unwrap();
    assert_eq!((same, core.host(&id).unwrap().label.as_str()), (id.clone(), "renamed"));
    core.undo(change.unwrap()).unwrap();
    assert_eq!(core.host(&id).unwrap().label, "web");
    core.remove_hosts(std::slice::from_ref(&id)).unwrap();
    assert!(matches!(core.edit_host_undoable(h), Err(Error::NotFound(_))));
    assert!(core.hosts().is_empty());

    let g = Group { name: "site".into(), ..Default::default() };
    let g = Group { id: core.save_group(g.clone()).unwrap(), ..g };
    assert!(core.edit_group_undoable(Group { name: "renamed".into(), ..g.clone() }).is_ok());
    core.remove_group(&g.id).unwrap();
    assert!(matches!(core.edit_group_undoable(g), Err(Error::NotFound(_))));
    assert!(core.groups().is_empty());
}

#[test]
fn moving_a_host_changes_only_its_group_and_can_be_undone() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let core = core(&rt);
    let voa = core.save_group(Group { name: "VOA".into(), ..Default::default() }).unwrap();
    let options = Options { username: Some("ana".into()), ..Default::default() };
    let h = Host { label: "web".into(), address: "web.example".into(), options, ..Default::default() };
    let id = core.save_host(h).unwrap();
    let before = core.host(&id).unwrap();
    let change = core.move_host(&id, Some(&voa)).unwrap();
    let after = core.host(&id).unwrap();
    assert_eq!(after.group.as_deref(), Some(voa.as_str()));
    assert_eq!(Host { group: None, ..after }, before, "only the group changed");
    // Unknown groups are refused, and so is the organisation's.
    assert!(matches!(core.move_host(&id, Some("gone")), Err(Error::NotFound(w)) if w == "that group"));
    assert!(matches!(core.move_host(&id, Some(shellglow_core::managed::GROUP)), Err(Error::Denied(_))));
    assert!(matches!(core.move_host("nobody", None), Err(Error::NotFound(_))));
    // Where it already is: nothing written, nothing to undo.
    assert_eq!(core.move_host(&id, Some(&voa)).unwrap(), None);
    core.undo(change.unwrap()).unwrap();
    assert_eq!(core.host(&id).unwrap().group, None);
}
