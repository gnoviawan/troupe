#![allow(clippy::unwrap_used)]

use super::super::events::Kind;
use super::super::test_phone::pairs;
use super::*;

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
