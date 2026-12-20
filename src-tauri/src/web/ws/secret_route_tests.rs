//! Secret answers require a subscribed human client and are never ledgered.
use super::tests::{route, test_env, test_outbound};
use super::*;
use std::sync::Arc;
#[tokio::test]
async fn secret_answers_require_a_subscriber_and_use_a_dedicated_handler() {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subscriptions = Arc::new(Subscriptions::default());
    let env = HandlerEnv {
        carrier: Carrier::Ipc,
        ..test_env(&acp, &relay, &registry, &tx, &subscriptions)
    };
    let frame = json!({ "id": "answer", "type": "answer_secret", "payload": { "questionId": "secret:FOO:id", "sessionId": "chat", "value": null } }).to_string();
    let refused = route(&frame, &env).await;
    assert_eq!(refused.err.unwrap().code.to_string(), "permission_denied");
    subscriptions.replace("chat", &[], ClientId::new());
    let expired = route(&frame, &env).await;
    assert_eq!(expired.err.unwrap().message, "credential request expired");
}

#[test]
fn secret_answers_bypass_the_ledger() {
    use crate::web::command_ledger::{class_of, Replay};
    assert_eq!(
        class_of("answer_secret").unwrap().1.replay,
        Some(Replay::Never)
    );
}
