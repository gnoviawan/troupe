#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Crew request payloads are checked before the store is reached. The store
//! itself is covered by `crate::crew::store_tests`.

use super::*;

fn code(reply: &WsReply) -> String {
    reply
        .err
        .as_ref()
        .map(|e| e.code.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_malformed_payload_is_a_validation_error() {
    let acp = AcpManager::new(vec![]);
    let cases = [
        handle_crew_member_upsert("c1".into(), &json!({ "member": { "id": "ana" } }), &acp).await,
        handle_crew_member_upsert("c2".into(), &json!({ "member": null, "extra": 1 }), &acp).await,
        handle_crew_member_let_go("c3".into(), &json!({ "id": "ana" })),
        handle_crew_group_upsert("c4".into(), &json!({})),
        handle_crew_group_delete("c5".into(), &json!({ "groupId": 7 })),
        handle_crew_set_paused("c6".into(), &json!({ "pausedUntil": "soon" })),
    ];
    for reply in cases {
        assert!(!reply.ok, "{}", reply.id);
        assert_eq!(code(&reply), "VALIDATION_ERROR", "{}", reply.id);
    }
}

#[test]
fn the_payloads_parse_with_only_their_required_fields() {
    let upsert: MemberUpsertPayload = serde_json::from_value(json!({
        "member": { "id": "ana", "name": "Ana", "brain": { "agentId": "claude-acp" } }
    }))
    .unwrap();
    assert_eq!(upsert.role, None);
    assert_eq!(upsert.member.brain.agent_id, "claude-acp");
    let group: GroupUpsertPayload = serde_json::from_value(json!({
        "group": { "id": "desk", "name": "Desk" }
    }))
    .unwrap();
    assert_eq!(group.group.hop_cap, crate::crew::model::DEFAULT_HOP_CAP);
    let resume: SetPausedPayload = serde_json::from_value(json!({ "pausedUntil": null })).unwrap();
    assert_eq!(resume.paused_until, None);
}
