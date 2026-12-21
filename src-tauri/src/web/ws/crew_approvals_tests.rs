#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::ws::tests::{test_env, test_outbound};

#[tokio::test]
async fn approval_reads_round_trip_and_mutations_require_command_ids() {
    let _store = crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &registry, &tx, &subs);
    for request in ["crew_requests", "crew_rules", "crew_always_asks"] {
        let wire = json!({"id":"read", "type":request, "payload":{}}).to_string();
        let parsed: WsRequest = serde_json::from_str(&wire).unwrap();
        let reply = super::super::commands::execute_request(parsed, &env).await;
        assert!(reply.ok, "{request}: {reply:?}");
        assert!(reply.payload.is_some());
        assert!(matches!(ws_requirement(request), Requirement::View));
    }
    for request in ["crew_request_edit", "crew_rule_from_request", "crew_rule_set_enabled", "crew_rule_delete"] {
        assert!(matches!(ws_requirement(request), Requirement::Write));
        let parsed = serde_json::from_value(json!({"id":"write", "type":request,"payload":{}})).unwrap();
        let reply = super::super::commands::execute_request(parsed, &env).await;
        assert!(!reply.ok);
        assert_eq!(reply.err.unwrap().code, "invalid_command_id");
    }
    let reply = handle_crew_approvals("unknown".into(), "crew_request_edit", &json!({"requestId":"missing", "text":"replacement"}), &env).await;
    assert_eq!(reply.err.unwrap().code, "VALIDATION_ERROR");
}
