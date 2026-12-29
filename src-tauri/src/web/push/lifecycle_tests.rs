use std::path::Path;
use std::sync::Arc;

use crate::web::auth::principal::{normalized_state_dir, RemoteAuth};

use super::events::{self, Event, Kind};
use super::lifecycle::{active_snapshot_for, is_active_for, PushDispatcherLease};

fn create_dir_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).expect("create symlink");
    }
    #[cfg(windows)]
    {
        crate::junction::create_junction(target, link).expect("create junction");
    }
}

#[tokio::test]
async fn lease_starts_deduplicates_per_state_dir_and_stops_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!is_active_for(dir.path()));

    let first = PushDispatcherLease::start(dir.path());
    assert!(is_active_for(dir.path()));

    let second = PushDispatcherLease::start(dir.path());
    assert!(is_active_for(dir.path()));

    // Publishing an event when no subscriptions exist creates no files on disk.
    events::publish(Event {
        id: "evt-idle".to_string(),
        host_id: None,
        state_dir: Some(dir.path().to_path_buf()),
        chat: Some("chat-1".to_string()),
        chat_title: None,
        kind: Kind::TurnFinished,
        created: events::now(),
        excluded_device: None,
        permission: None,
        end: Default::default(),
    });
    assert!(!dir.path().join("remote").exists());

    first.stop().await;
    assert!(is_active_for(dir.path()));

    second.stop().await;
    assert!(!is_active_for(dir.path()));
}

#[tokio::test]
async fn empty_state_dir_returns_inert_lease() {
    let lease = PushDispatcherLease::start(Path::new(""));
    lease.stop().await;
}

#[tokio::test]
async fn symlinked_parent_with_nonexistent_state_dir_reuses_same_dispatcher_after_creation() {
    let root = tempfile::tempdir().unwrap();
    let real_parent = root.path().join("real-parent");
    std::fs::create_dir_all(&real_parent).unwrap();
    let linked_parent = root.path().join("linked-parent");
    create_dir_link(&real_parent, &linked_parent);

    let via_symlink = linked_parent.join("nested").join("state-dir");
    let via_real = real_parent.join("nested").join("state-dir");
    assert!(!via_symlink.exists());
    assert!(!via_real.exists());

    let key_before = normalized_state_dir(&via_symlink);
    let expected_key = std::fs::canonicalize(&real_parent)
        .unwrap()
        .join("nested")
        .join("state-dir");
    assert_eq!(key_before, expected_key);
    assert_eq!(normalized_state_dir(&via_real), expected_key);
    // Computing the key must not create any missing directories.
    assert!(!via_symlink.exists());
    assert!(!real_parent.join("nested").exists());

    let first = PushDispatcherLease::start(&via_symlink);
    assert!(!via_symlink.exists());
    let (refs_before, dispatcher_before) =
        active_snapshot_for(&via_symlink).expect("first lease active");
    assert_eq!(refs_before, 1);

    std::fs::create_dir_all(&via_symlink).unwrap();
    let key_after = normalized_state_dir(&via_symlink);
    assert_eq!(key_after, key_before);
    assert_eq!(normalized_state_dir(&via_real), key_before);

    let second = PushDispatcherLease::start(&via_symlink);
    let (refs_after_second, dispatcher_after_second) =
        active_snapshot_for(&via_symlink).expect("second lease active");
    assert_eq!(refs_after_second, 2);
    assert!(Arc::ptr_eq(&dispatcher_before, &dispatcher_after_second));

    let third = PushDispatcherLease::start(&via_real);
    let (refs_after_third, dispatcher_after_third) =
        active_snapshot_for(&via_real).expect("third lease active");
    assert_eq!(refs_after_third, 3);
    assert!(Arc::ptr_eq(&dispatcher_before, &dispatcher_after_third));

    drop((dispatcher_before, dispatcher_after_second, dispatcher_after_third));

    first.stop().await;
    assert_eq!(active_snapshot_for(&via_symlink).map(|(r, _)| r), Some(2));
    second.stop().await;
    assert_eq!(active_snapshot_for(&via_symlink).map(|(r, _)| r), Some(1));
    third.stop().await;
    assert!(!is_active_for(&via_symlink));
    assert!(!is_active_for(&via_real));

    // Verify RemoteAuth::shared / shared_open share the same normalized key
    // before and after creating a not-yet-existing state dir under a symlink.
    let auth_via_symlink = linked_parent.join("auth-nested").join("state");
    let auth_via_real = real_parent.join("auth-nested").join("state");
    assert!(!auth_via_symlink.exists());
    assert!(RemoteAuth::shared_open(&auth_via_symlink).is_none());
    let auth_key_before = normalized_state_dir(&auth_via_symlink);
    std::fs::create_dir_all(&auth_via_symlink).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&auth_via_symlink, std::fs::Permissions::from_mode(0o700))
            .unwrap();
    }
    assert_eq!(normalized_state_dir(&auth_via_symlink), auth_key_before);
    let auth_first = RemoteAuth::shared(auth_via_symlink.clone()).unwrap();
    assert_eq!(auth_first.dir(), auth_key_before.as_path());
    let auth_second = RemoteAuth::shared(auth_via_symlink.clone()).unwrap();
    let auth_third = RemoteAuth::shared(auth_via_real).unwrap();
    let auth_open = RemoteAuth::shared_open(&auth_via_symlink).expect("shared_open hit");
    assert!(Arc::ptr_eq(&auth_first, &auth_second));
    assert!(Arc::ptr_eq(&auth_first, &auth_third));
    assert!(Arc::ptr_eq(&auth_first, &auth_open));
}
