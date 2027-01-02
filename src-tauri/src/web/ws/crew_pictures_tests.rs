#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A member's own picture over the socket. What is kept of a file and for how
//! long is in `crate::crew::pictures`, and who may ask in `capability_tests`.

use super::*;
use crate::crew::installed_for_test;
use crate::web::ws::tests::{route, test_env, test_outbound};

/// One orange pixel.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP43+DwHwAHAAK/K9fH4gAAAABJRU5ErkJggg==";

async fn ask(request: &str, payload: Value) -> WsReply {
    installed_for_test();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let env = test_env(&acp, &relay, &Arc::new(ProjectRegistry::new()), &tx, &subs);
    let frame = json!({ "id": "r", "type": request, "payload": payload });
    route(&frame.to_string(), &env).await
}

#[tokio::test]
async fn a_picture_is_stored_and_read_again_by_its_mark() {
    let added = ask("crew_picture_add", json!({ "data": PIXEL })).await;
    let mark = added.payload.expect("a mark")["picture"].clone();
    let read = ask("crew_picture_get", json!({ "picture": mark })).await;
    let read: CrewPicture = serde_json::from_value(read.payload.expect("a picture")).unwrap();
    assert_eq!(json!(read.picture), mark);
    let png = base64::engine::general_purpose::STANDARD
        .decode(read.data)
        .unwrap();
    assert!(png.starts_with(b"\x89PNG"));
}

#[tokio::test]
async fn a_refusal_has_its_code() {
    for (request, payload, code) in [
        (
            "crew_picture_add",
            json!({ "data": "PHN2Zz4=" }),
            "VALIDATION_ERROR",
        ),
        ("crew_picture_add", json!({}), "VALIDATION_ERROR"),
        (
            "crew_picture_get",
            json!({ "picture": "../crew.json" }),
            "not_found",
        ),
    ] {
        let refused = ask(request, payload).await.err.expect("a refusal");
        assert_eq!(refused.code, code, "{request}");
    }
}
