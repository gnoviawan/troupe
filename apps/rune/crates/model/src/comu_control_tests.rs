use serde_json::json;

use super::*;

#[test]
fn active_and_stopped_follow_the_host_events() {
    let mut c = ComuControl::default();
    assert!(c.on_event("comu_session_active", &json!({ "sessionId": "s1", "active": true, "seq": 1 })));
    assert!(c.drives("s1"));
    assert!(!c.drives("s2"));
    assert!(c.on_event("comu_stop_changed", &json!({ "sessionId": "s1", "stopped": true, "seq": 2 })));
    assert!(c.stopped("s1"));
    assert!(c.on_event("comu_session_active", &json!({ "sessionId": "s1", "active": false, "seq": 3 })));
    assert!(!c.drives("s1"));
}

#[test]
fn an_older_event_cannot_undo_a_newer_one() {
    let mut c = ComuControl::default();
    c.set_active("s1", true, Some(5));
    assert!(!c.set_active("s1", false, Some(4)), "seq 4 is older than 5");
    assert!(c.drives("s1"));
    assert!(c.set_active("s1", false, Some(5)), "the same seq applies");
    assert!(!c.drives("s1"));
    assert!(c.set_active("s1", true, None), "no seq always applies");
}

#[test]
fn stop_and_active_keep_their_own_seqs() {
    let mut c = ComuControl::default();
    c.set_active("s1", true, Some(9));
    assert!(c.set_stopped("s1", true, Some(1)));
    assert!(c.stopped("s1"));
}

#[test]
fn a_payload_without_a_session_or_of_another_kind_is_ignored() {
    let mut c = ComuControl::default();
    assert!(!c.on_event("comu_session_active", &json!({ "active": true })));
    assert!(!c.on_event("comu_session_active", &json!({ "sessionId": "", "active": true })));
    assert!(!c.on_event("browser_stop_changed", &json!({ "sessionId": "s1", "stopped": true })));
    assert_eq!(c, ComuControl::default());
}

#[test]
fn a_resubscribe_installs_the_hosts_state_unless_an_event_is_newer() {
    let mut c = ComuControl::default();
    assert!(c.install("s1", &json!({ "active": true, "stopped": false, "seq": 4 })));
    assert!(c.drives("s1"));
    c.set_stopped("s1", true, Some(9));
    assert!(!c.install("s1", &json!({ "active": true, "stopped": false, "seq": 5 })), "the stop at seq 9 is newer");
    assert!(c.stopped("s1"));
    assert!(c.install("s1", &json!({ "active": false, "stopped": true, "seq": 10 })));
    assert!(!c.drives("s1"));
    assert!(!c.install("s1", &json!({ "active": true })), "no seq, nothing installed");
}
