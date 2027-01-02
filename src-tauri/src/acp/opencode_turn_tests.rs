use serde_json::json;

use super::*;
use crate::acp::events::AcpErrorDetail;
use crate::acp::provider_errors::{classify_provider_error, tag_provider_error};

fn detail(kind: &str, message: &str) -> AcpErrorDetail {
    AcpErrorDetail {
        message: message.into(),
        code: Some(-32603),
        data: Some(json!({ "status": 403, VERDICT: { "kind": kind } })),
        rpc_message_len: Some(message.len() as u32),
        timed_out: false,
        connection_closed: false,
        in_circles: None,
    }
}

#[test]
fn the_verdict_decides_the_provider_code() {
    assert_eq!(
        classify_provider_error(&detail("limit", "Pay up")),
        Some(ProviderErrorKind::QuotaExceeded)
    );
    assert_eq!(
        classify_provider_error(&detail("rejected", "No")),
        Some(ProviderErrorKind::RequestRejected)
    );
    assert_eq!(
        tag_provider_error(&detail("command", "Usage: /quota")),
        "Usage: /quota"
    );
    assert_eq!(
        tag_provider_error(&detail("limit", "Pay up")),
        "ACP_PROVIDER_QUOTA_EXCEEDED: Pay up"
    );
}

#[test]
fn usage_is_read_from_the_response() {
    let response = json!({ "usage": { "inputTokens": 400, "outputTokens": 60, "thoughtTokens": 40, "cachedReadTokens": 600, "totalTokens": 1100 } });
    let usage = TurnUsage::of_response(&response).unwrap();
    assert_eq!(
        json!(usage),
        json!({ "input": 400, "output": 60, "reasoning": 40, "cacheRead": 600, "total": 1100 })
    );
    let event = json!({ "usage": usage });
    assert_eq!(
        crate::acp::session_persistence::sanitize_value(None, &event),
        event
    );
    assert_eq!(TurnUsage::of_event(&event), Some(usage));
    assert_eq!(
        TurnUsage::of_response(&json!({ "usage": { "inputTokens": 5, "outputTokens": 2 } }))
            .unwrap()
            .total,
        7
    );
    assert_eq!(
        TurnUsage::of_response(&json!({ "usage": { "totalTokens": 0 } })),
        None
    );
    assert_eq!(TurnUsage::of_response(&json!({})), None);
}

#[test]
fn only_a_command_error_is_a_hint() {
    let end = |kind: &str| json!({ "error": { "message": "m", "opencode": { "kind": kind } } });
    assert!(is_hint(&end("command")));
    assert!(!is_hint(&end("limit")));
    assert!(!is_hint(&json!({ "stopReason": "error" })));
    let kept = json!({ "opencode": { "kind": "sign-in", "name": "provider.auth", "status": 401, "resetsAt": 5 } });
    assert_eq!(
        crate::acp::session_persistence::sanitize_value(None, &kept),
        kept
    );
}
