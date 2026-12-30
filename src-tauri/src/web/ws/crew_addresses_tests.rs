#![allow(clippy::unwrap_used)]
//! The two requests as a client sends them.

use super::*;
use crate::web::ws::tests::{test_env, test_outbound};

struct Host {
    env: HandlerEnv,
    _out: OutboundReceiver,
}

fn host() -> Host {
    let _ = crate::crew::installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, out) = test_outbound();
    let env = test_env(
        &acp,
        &relay,
        &Arc::new(ProjectRegistry::new()),
        &tx,
        &Arc::new(Subscriptions::default()),
    );
    Host { env, _out: out }
}

impl Host {
    async fn send(&self, request: &str, command: &str, payload: Value) -> WsReply {
        let wire = json!({ "id": "r", "type": request, "payload": payload, "command_id": command });
        let request = serde_json::from_value(wire).unwrap();
        Box::pin(super::super::commands::execute_request(request, &self.env)).await
    }

    /// Whether the list has `address`. Other tests write into the same crew.
    async fn has(&self, address: &str) -> bool {
        let list = self
            .send("crew_addresses", "read", json!({ "query": address }))
            .await;
        let list = list.payload.unwrap();
        let rows = list["addresses"].as_array().unwrap();
        rows.iter().any(|row| row["address"] == address)
    }
}

const FORGET: &str = "crew_address_forget";

#[tokio::test]
async fn an_address_is_removed_and_put_back_and_a_resend_does_neither_again() {
    let host = host();
    let address = "anna@removed-shop.example";
    let write = format!("Write to {address}");
    crate::crew::installed_for_test().user_wrote(None, &write, "");
    assert!(host.has(address).await);

    let remove = json!({ "address": address });
    let removed = host.send(FORGET, "remove-1", remove.clone()).await;
    assert!(removed.payload.unwrap()["total"].is_u64());
    assert!(!host.has(address).await);
    let back = json!({ "address": address, "undone": true });
    assert!(host.send(FORGET, "back-1", back).await.ok);
    assert!(host.has(address).await);

    let resent = host.send(FORGET, "remove-1", remove).await;
    assert!(resent.ok);
    assert!(host.has(address).await, "the first answer once more");
}

#[tokio::test]
async fn no_refusal_repeats_what_was_sent() {
    let host = host();
    let secret = "anna@never-named.example";
    let long = format!("{}{secret}", "a".repeat(5_000));
    for (request, payload, code) in [
        (
            "crew_addresses",
            json!({ "query": 7, "after": secret }),
            "VALIDATION_ERROR",
        ),
        (
            "crew_addresses",
            json!({ "after": secret }),
            "VALIDATION_ERROR",
        ),
        (
            "crew_addresses",
            json!({ secret: true }),
            "VALIDATION_ERROR",
        ),
        (
            "crew_addresses",
            json!({ "query": long }),
            "VALIDATION_ERROR",
        ),
        (FORGET, json!({ "address": [secret] }), "VALIDATION_ERROR"),
        (FORGET, json!({ "address": long }), "VALIDATION_ERROR"),
        (
            FORGET,
            json!({ "address": secret, "undone": true }),
            "not_found",
        ),
    ] {
        let command = uuid::Uuid::new_v4().to_string();
        let refused = host.send(request, &command, payload).await.err.unwrap();
        assert_eq!(refused.code, code, "{request}");
        assert!(!refused.message.contains("anna"), "{request}");
    }
    let without = json!({ "id": "r", "type": FORGET, "payload": { "address": secret } });
    let request = serde_json::from_value(without).unwrap();
    let refused = Box::pin(super::super::commands::execute_request(request, &host.env)).await;
    assert_eq!(refused.err.unwrap().code, "invalid_command_id");
}
