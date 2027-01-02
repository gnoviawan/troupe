use serde_json::json;

use super::*;

fn ask(rdz: &PermissionRendezvous, id: &str, agent: &str) {
    rdz.register_event(
        &json!({ "agentId": agent, "sessionId": "s", "requestId": id,
        "turnId": "t1", "options": [] }),
    );
}

fn listed(rdz: &PermissionRendezvous) -> Vec<String> {
    rdz.pending_requests("s")
        .iter()
        .map(|r| r["requestId"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_turn_end_keeps_the_named_requests_and_promotes_them() {
    let rdz = PermissionRendezvous::default();
    let agent = AgentId("a".into());
    ask(&rdz, "own", "a");
    ask(&rdz, "kid", "a");
    ask(&rdz, "other", "b");
    let kept = kept_permissions(&json!({ "keptPermissions": ["kid", "late", "gone"] }));
    assert_eq!(
        rdz.release_turn_keeping("s", Some("t1"), Some(&agent), &kept),
        1
    );
    assert_eq!(listed(&rdz), ["kid", "other"]);
    assert!(rdz.is_outstanding("kid"));

    // Registrations that land after the turn end.
    ask(&rdz, "late", "a");
    ask(&rdz, "stale", "a");
    rdz.withdraw("gone");
    ask(&rdz, "gone", "a");
    assert_eq!(listed(&rdz), ["kid", "other", "late"]);

    rdz.withdraw("kid");
    assert_eq!(listed(&rdz), ["other", "late"]);
    assert_eq!(rdz.release_turn_keeping("s", None, Some(&agent), &[]), 1);
    assert_eq!(listed(&rdz), ["other"]);
    assert!(kept_permissions(&json!({})).is_empty());
}
