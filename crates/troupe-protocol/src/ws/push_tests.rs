use super::{PushKeys, PushSubscribePayload, PushSubscription};

#[test]
fn push_debug_redacts_keys_and_endpoint_path() {
    let keys = PushKeys { p256dh: "secret-p256dh".into(), auth: "secret-auth".into() };
    let subscription = PushSubscription {
        endpoint: "https://push.example/secret-path?query=secret-query".into(),
        keys,
        expiration_time: None,
    };
    let payload = PushSubscribePayload { subscription, origin: "https://origin.example".into(), hide_content: true };
    let subscription_debug = format!("{:?}", payload.subscription);
    for debug in [format!("{:?}", payload.subscription.keys), subscription_debug.clone(), format!("{payload:?}")] {
        for secret in ["secret-auth", "secret-p256dh", "secret-path", "secret-query"] {
            assert!(!debug.contains(secret), "{secret} leaked in {debug}");
        }
    }
    assert!(subscription_debug.contains("https://push.example"));
}
