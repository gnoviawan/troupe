//! Steering capability negotiation and `_session/steering` reply parsing.

use agent_client_protocol::schema::v1::{AgentCapabilities, Meta};
use serde_json::json;

use super::steer::{merge_steering_meta, parse_steering_reply, steering_params, supports_steering};
use super::*;

fn meta(value: serde_json::Value) -> Meta {
    value.as_object().expect("object").clone()
}

#[test]
fn initialize_meta_steering_lands_on_capabilities() {
    // OpenCode 2.6.1's `initialize` puts it on the response `_meta`.
    let mut caps = AgentCapabilities::default();
    caps.meta = Some(meta(json!({ "opencode/child-session-updates": true })));
    let supported = merge_steering_meta(
        &mut caps,
        Some(&meta(json!({ "steering": { "supported": true } }))),
    );
    assert!(supported);
    assert!(supports_steering(&caps));
    let wire = serde_json::to_value(&caps).unwrap();
    assert_eq!(wire["_meta"]["steering"], json!({ "supported": true }));
    assert_eq!(
        wire["_meta"]["opencode/child-session-updates"],
        json!(true),
        "the agent's own capability meta is kept"
    );
}

#[test]
fn no_or_false_steering_meta_is_unsupported() {
    let mut caps = AgentCapabilities::default();
    assert!(!merge_steering_meta(&mut caps, None));
    assert!(caps.meta.is_none(), "nothing is invented");
    assert!(!merge_steering_meta(
        &mut caps,
        Some(&meta(json!({ "steering": { "supported": false } })))
    ));
    assert!(!supports_steering(&caps));
    let mut odd = AgentCapabilities::default();
    odd.meta = Some(meta(json!({ "steering": true })));
    assert!(
        !supports_steering(&odd),
        "only `{{supported: true}}` counts"
    );
}

#[test]
fn steering_params_match_opencode() {
    let params = steering_params(
        &SessionId::new("ses_1"),
        &[ContentBlock::Text(
            agent_client_protocol::schema::v1::TextContent::new("reply PINEAPPLE"),
        )],
    );
    assert_eq!(
        params,
        json!({ "sessionId": "ses_1", "prompt": [{ "type": "text", "text": "reply PINEAPPLE" }] })
    );
}

#[test]
fn steering_replies_parse() {
    assert_eq!(
        parse_steering_reply(&json!({ "outcome": "injected" }), Some("t1".into())),
        Ok(SteerResult::Injected {
            turn_id: Some("t1".into())
        })
    );
    assert_eq!(
        parse_steering_reply(
            &json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }),
            None
        ),
        Ok(SteerResult::PromptRequired {
            reason: Some("noRunningTurn".into())
        })
    );
    assert!(parse_steering_reply(&json!({ "outcome": "queued" }), None).is_err());
    assert!(parse_steering_reply(&json!({}), None).is_err());
}
