//! `steer_prompt` payload parsing, reply shape and error codes.

use super::*;
use crate::acp::SteerResult;

#[test]
fn content_wins_over_text_and_blank_input_is_refused() {
    let blocks = steer_content(
        Some("ignored".into()),
        Some(vec![json!({ "type": "text", "text": "from content" })]),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&blocks).unwrap(),
        json!([{ "type": "text", "text": "from content" }])
    );
    let blocks = steer_content(Some("use staging".into()), Some(vec![])).unwrap();
    assert_eq!(
        serde_json::to_value(&blocks).unwrap(),
        json!([{ "type": "text", "text": "use staging" }])
    );
    assert!(steer_content(Some("   ".into()), None).is_err());
    assert!(steer_content(None, None).is_err());
    assert!(steer_content(None, Some(vec![json!({ "type": "nope" })])).is_err());
}

#[test]
fn reply_names_the_outcome() {
    let injected = steer_reply(SteerResult::Injected {
        turn_id: Some("t1".into()),
    });
    assert_eq!(
        serde_json::to_value(injected).unwrap(),
        json!({ "outcome": "injected" })
    );
    let required = steer_reply(SteerResult::PromptRequired {
        reason: Some("noRunningTurn".into()),
    });
    assert_eq!(
        serde_json::to_value(required).unwrap(),
        json!({ "outcome": "promptRequired", "reason": "noRunningTurn" })
    );
}

#[tokio::test]
async fn malformed_payload_and_unknown_agent_are_refused() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let relay = Arc::new(WsRelaySink::new());
    let reply = handle_steer_prompt(
        "r1".into(),
        &json!({ "agentId": "a", "sessionId": "s", "text": "hi", "extra": 1 }),
        &acp,
        &relay,
    )
    .await;
    assert_eq!(
        reply.err.unwrap().code,
        "unsupported",
        "unknown fields are refused"
    );
    let reply = handle_steer_prompt(
        "r2".into(),
        &json!({ "agentId": "a", "sessionId": "s", "text": "hi" }),
        &acp,
        &relay,
    )
    .await;
    assert_eq!(reply.err.unwrap().code, "not_found");
}

/// Refused before the agent is even looked for, so no words reach the turn.
#[tokio::test]
async fn nobody_steers_a_members_turn_for_a_group() {
    crate::crew::place::test_place_chat("steer-raka", "chat-steer-raka");
    let reply = handle_steer_prompt(
        "r1".into(),
        &json!({ "agentId": "a", "sessionId": "chat-steer-raka", "text": "hi" }),
        &Arc::new(AcpManager::new(vec![])),
        &Arc::new(WsRelaySink::new()),
    )
    .await;
    assert_eq!(reply.err.unwrap().code, "not_the_personal_chat");
}
