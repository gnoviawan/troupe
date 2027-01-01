#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The projects of the crew over the socket. The store is one for all tests, so
//! none of them leaves a project in it: `crate::crew::projects` has the rest.

use super::*;
use crate::crew::installed_for_test;
use crate::web::ws::tests::{route, test_env, test_outbound};

async fn set(payload: Value) -> WsReply {
    installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &Arc::new(ProjectRegistry::new()), &tx, &subs);
    let frame = json!({ "id": "r", "type": "crew_projects_set", "payload": payload });
    route(&frame.to_string(), &env).await
}

async fn refusal(payload: Value) -> (String, String) {
    let refused = set(payload).await.err.expect("a refusal");
    (refused.code, refused.message)
}

#[tokio::test]
async fn the_answer_is_the_list_and_each_refusal_has_its_code_and_its_sentence() {
    let none = set(json!({ "projects": [] })).await;
    assert_eq!(none.payload, Some(json!({ "projects": [] })));
    let many: Vec<String> = (0..13).map(|at| format!("p{at}")).collect();
    let limit = "The crew can know 12 projects. Take one away first.";
    let gone = "This project is not in Troupe any more.";
    for (ids, code, says) in [
        (json!(many), "CREW_PROJECTS_LIMIT", limit),
        (json!(["nowhere"]), "CREW_PROJECT_UNKNOWN", gone),
    ] {
        let refused = refusal(json!({ "projects": ids })).await;
        assert_eq!(refused, (code.to_string(), says.to_string()));
    }
    let (code, _) = refusal(json!({ "projects": "p1" })).await;
    assert_eq!(code, "VALIDATION_ERROR");
}
