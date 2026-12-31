use super::{sender::*, vapid::VapidKey};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
#[test]
fn endpoints() {
    for value in ["http://example.com", "https://example.com:8443", "https://127.0.0.1", "https://10.0.0.5", "https://192.168.1.2", "https://[::1]", "https://[fd00::1]"] {
        assert!(validate_endpoint(value).is_err(), "{value}");
    }
    assert!(validate_endpoint("https://example.com/push").is_ok());
}
#[test]
fn responses() {
    assert_eq!(classify(410, None), Outcome::Gone);
    assert_eq!(classify(404, None), Outcome::Gone);
    assert_eq!(classify(201, None), Outcome::Delivered);
    assert_eq!(classify(429, Some("120")), Outcome::RetryAfter(std::time::Duration::from_secs(120)));
    assert_eq!(classify(503, Some("7")), Outcome::RetryAfter(std::time::Duration::from_secs(7)));
    assert_eq!(classify(503, None), Outcome::Rejected(503));
}
#[test]
fn past_http_date_retries_immediately() {
    assert_eq!(classify(429, Some("Wed, 21 Oct 2015 07:28:00 GMT")), Outcome::RetryAfter(std::time::Duration::ZERO));
    assert_eq!(classify(503, Some("Sunday, 06-Nov-94 08:49:37 GMT")), Outcome::RetryAfter(std::time::Duration::ZERO));
    assert_eq!(classify(503, Some("Sun Nov  6 08:49:37 1994")), Outcome::RetryAfter(std::time::Duration::ZERO));
}

#[test]
fn special_purpose_literals() {
    for endpoint in ["https://[2001:2::1]", "https://[3fff::1]", "https://192.88.99.2", "https://[::ffff:10.0.0.1]"] {
        assert!(validate_endpoint(endpoint).is_err(), "{endpoint}");
    }
    for endpoint in ["https://8.8.8.8", "https://[2606:4700::1111]"] {
        assert!(validate_endpoint(endpoint).is_ok(), "{endpoint}");
    }
}

#[test]
fn a_push_asks_to_be_delivered_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let vapid = VapidKey::load_or_create(dir.path(), "mailto:admin@example.com").unwrap();
    let url = validate_endpoint("https://example.com/push").unwrap();
    // The receiver of RFC 8291, appendix A.
    let public_key = B64.decode("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4").unwrap();
    let auth = B64.decode("BTBZMqHH6r4Tts7J_aSIgg").unwrap();

    let request = build_request(&reqwest::Client::new(), &url, &public_key, &auth, b"{}", &vapid, 900).unwrap();

    for (name, value) in [("TTL", "300"), ("Urgency", "high"), ("Content-Encoding", "aes128gcm"), ("Content-Type", "application/octet-stream")] {
        assert_eq!(request.headers().get(name).and_then(|v| v.to_str().ok()), Some(value), "{name}");
    }
}
