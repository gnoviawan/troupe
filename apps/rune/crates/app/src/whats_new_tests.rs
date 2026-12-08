use serde_json::json;

use crate::State;
use crate::tests::{present, runtime_with};

fn release() -> serde_json::Value {
    json!({"version":"1.2.3","notes":"## Added\n- Faster startup","htmlUrl":"https://github.com/gnoviawan/troupe/releases/tag/v1.2.3"})
}

#[test]
fn a_release_answer_opens_the_modal_and_got_it_closes_it() {
    let mut s = crate::tests::loaded();
    s.whats_new.asked = true;
    s.whats_new_fetched(Ok(release()));
    assert!(s.overlays.is_open(crate::whats_new::MODAL));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    for key in [
        "whats-new-modal-dialog",
        "release-notes",
        "view-on-github",
        "got-it",
    ] {
        assert!(present(&rt, key), "the modal shows {key}");
    }
    crate::tests::tap(&mut rt, "got-it");
    assert!(!rt.state.overlays.is_open(crate::whats_new::MODAL));
    assert!(rt.state.whats_new.modal.is_none());
}

#[test]
fn a_missing_release_or_failed_fetch_never_opens() {
    let mut s = State::default();
    s.whats_new.asked = true;
    s.whats_new_fetched(Ok(serde_json::Value::Null));
    assert!(s.whats_new.modal.is_none());
    s.whats_new.asked = true;
    s.whats_new_fetched(Err(client::http::HttpError::Network("down".into())));
    assert!(s.whats_new.modal.is_none());
}
