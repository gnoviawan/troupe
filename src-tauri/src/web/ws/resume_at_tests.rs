use std::sync::Arc;

use serde_json::{json, Value};

use crate::acp::AcpManager;

/// Whether each of the three handlers refused `payload` as malformed. A host
/// without supervisors refuses a well-formed one for another reason.
async fn malformed(payload: Value) -> Vec<bool> {
    let acp = Arc::new(AcpManager::new(Vec::new()));
    let id = || "1".to_string();
    let replies = [
        super::super::handle_set_claude_resume(id(), &payload, &acp).await,
        super::super::handle_set_codex_resume(id(), &payload, &acp).await,
        super::super::handle_set_antigravity_resume(id(), &payload, &acp).await,
    ];
    replies
        .into_iter()
        .map(|reply| {
            reply
                .err
                .expect("no supervisor runs")
                .message
                .starts_with("malformed")
        })
        .collect()
}

#[tokio::test]
async fn a_resume_time_may_be_a_whole_float() {
    for payload in [
        json!({ "sessionId": "s", "at": 2_000_000_000_000_u64 }),
        json!({ "sessionId": "s", "at": 2_000_000_000_000.0_f64 }),
        json!({ "sessionId": "s", "at": null }),
        json!({ "sessionId": "s" }),
    ] {
        assert_eq!(malformed(payload.clone()).await, [false; 3], "{payload}");
    }
}

#[tokio::test]
async fn a_resume_time_that_is_no_whole_count_is_refused() {
    for at in [json!(1.5), json!(-1), json!(-1.0), json!(1e30), json!("12")] {
        let payload = json!({ "sessionId": "s", "at": at });
        assert_eq!(malformed(payload.clone()).await, [true; 3], "{payload}");
    }
}
