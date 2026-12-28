use serde_json::json;

use super::{PushKeys, PushSubscribePayload, PushSubscription};

#[test]
fn push_debug_redacts_keys_and_endpoint_path() {
    let keys = PushKeys { p256dh: "secret-p256dh".into(), auth: "secret-auth".into() };
    let subscription = PushSubscription {
        endpoint: "https://push.example/secret-path?query=secret-query".into(),
        keys,
        expiration_time: None,
    };
    let payload = PushSubscribePayload { subscription, origin: "https://origin.example".into(), hide_content: true, kinds: None };
    let subscription_debug = format!("{:?}", payload.subscription);
    for debug in [format!("{:?}", payload.subscription.keys), subscription_debug.clone(), format!("{payload:?}")] {
        for secret in ["secret-auth", "secret-p256dh", "secret-path", "secret-query"] {
            assert!(!debug.contains(secret), "{secret} leaked in {debug}");
        }
    }
    assert!(subscription_debug.contains("https://push.example"));
}

#[test]
fn a_subscribe_request_reads_its_list_and_survives_words_it_does_not_know() {
    let request = |kinds: serde_json::Value| {
        let mut request = json!({
            "subscription": { "endpoint": "https://push.example/1", "keys": { "p256dh": "p", "auth": "a" } },
            "origin": "https://phone.example",
            "hideContent": true
        });
        if !kinds.is_null() {
            request["kinds"] = kinds;
        }
        request
    };
    let read = |value: &serde_json::Value| serde_json::from_value::<PushSubscribePayload>(value.clone()).unwrap();
    for unchanged in [
        request(json!(null)),
        request(json!([])),
        request(json!(["permission-needed", "question-waiting", "turn-finished", "turn-failed", "device-paired", "device-changes-requested"])),
    ] {
        assert_eq!(serde_json::to_value(read(&unchanged)).unwrap(), unchanged);
    }
    let newer = read(&request(json!(["turn-failed", "a-later-word"])));
    assert!(newer.kinds.as_ref().unwrap().contains(&super::PushKind::TurnFailed));
    assert!(!newer.kinds.as_ref().unwrap().contains(&super::PushKind::TurnFinished));
}
