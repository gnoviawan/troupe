use super::*;

#[test]
fn ndjson_frames_split_across_chunks() {
    let mut lines = NdjsonLines::default();
    assert!(lines.push(b"{\"type\":\"prep").is_empty());
    let got = lines.push(b"aring\"}\n{\"type\":\"progress\",\"line\":\"a\"}\nnot json\n{\"type\":\"result\",");
    assert_eq!(got.len(), 2);
    assert_eq!(got[1]["line"], "a");
    assert!(lines.push(b"\"result\":{\"success\":true,\"data\":{\"path\":\"/w\"}}}").is_empty());
    let last = lines.finish().expect("the unterminated last frame");
    assert_eq!(stream_result(&last), Some(Ok(serde_json::json!({"path": "/w"}))));
    assert_eq!(stream_result(&got[0]), None);
    let refused = serde_json::json!({"type": "result", "result": {"success": false, "error": "e", "code": "BRANCH_EXISTS"}});
    assert!(matches!(stream_result(&refused), Some(Err(HttpError::Refused { code, .. })) if code == "BRANCH_EXISTS"));
    assert!(is_ndjson("application/x-ndjson"));
    assert!(!is_ndjson("application/json"));
}

#[test]
fn a_secret_body_never_prints() {
    let write = HttpRequest {
        method: Method::Put,
        path: "/api/automation-secrets".to_owned(),
        body: Some(serde_json::json!({ "name": "K", "value": "hunter2" })),
        command_id: None,
    };
    let text = format!("{write:?}");
    assert!(!text.contains("hunter2"));
    assert!(text.contains("<redacted>"));
    let plain = HttpRequest {
        path: "/api/automations".to_owned(),
        ..write
    };
    assert!(format!("{plain:?}").contains("hunter2"));
}
