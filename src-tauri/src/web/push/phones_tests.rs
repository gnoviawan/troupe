#![allow(clippy::unwrap_used)]

use super::super::dispatcher_tests::{add_device, subscribe_for_kinds};
use super::super::events::{Kind, TurnEnd};
use super::super::test_phone::pairs;
use super::*;
use crate::web::auth::registry::{Access, Approval};

#[tokio::test]
async fn only_a_phone_that_gets_pushes_counts() {
    let dir = tempfile::tempdir().unwrap();
    let of = |state_dir: Option<&std::path::Path>| Event {
        id: "turn-1".to_string(),
        host_id: None,
        state_dir: state_dir.map(std::path::Path::to_path_buf),
        chat: Some("mia-chat".to_string()),
        chat_title: None,
        kind: Kind::TurnFinished,
        created: now(),
        excluded_device: None,
        permission: None,
        end: Default::default(),
    };
    let event = of(Some(dir.path()));
    assert!(!gets(&event), "nobody is paired");
    for name in ["Safari on iPad", "Chrome on Windows"] {
        pairs(dir.path(), name);
        assert!(!gets(&event), "{name}");
    }
    pairs(dir.path(), "Chrome on Android");
    assert!(gets(&event));
    assert!(!gets(&of(None)), "of a host that nobody knows");
}

/// What does not ring there has to ring somewhere else.
#[tokio::test]
async fn a_phone_that_asked_for_other_pushes_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    let (phone, full) = ("Chrome on Android", Access::FullControl);
    add_device(&auth, phone, full.clone(), Approval::Approved);
    let only_failed = serde_json::json!({ "kinds": ["turn-failed"] });
    let endpoint = "https://8.8.8.8/phone";
    subscribe_for_kinds(&auth, phone, full, endpoint, true, only_failed);
    let ended = |end| Event {
        id: "turn-1".to_string(),
        host_id: None,
        state_dir: Some(dir.path().to_path_buf()),
        chat: Some("mia-chat".to_string()),
        chat_title: None,
        kind: Kind::TurnFinished,
        created: now(),
        excluded_device: None,
        permission: None,
        end: Some(end),
    };
    assert!(!gets(&ended(TurnEnd::Done)));
    assert!(gets(&ended(TurnEnd::Failed)));
}
