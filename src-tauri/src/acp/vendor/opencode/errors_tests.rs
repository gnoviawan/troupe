use super::*;
use crate::acp::vendor::opencode::tests::Rig;

fn judged(mut error: Value) -> (String, Option<Failure>) {
    judge(&mut error, 1_000);
    let message = error["message"].as_str().unwrap().to_string();
    (message, Failure::of_data(error.get("data")))
}

fn session(name: &str, status: u16) -> Value {
    json!({ "code": -32603, "message": "Internal error: words", "data": { "service": "session", "errorName": name, "status": status } })
}

fn kind(error: Value) -> FailureKind {
    judged(error).1.unwrap().kind
}

#[test]
fn a_refused_sign_in_is_known_by_its_code() {
    let (message, failure) = judged(
        json!({ "code": -32000, "message": "Authentication required: provider authentication required", "data": {} }),
    );
    assert_eq!(failure.unwrap().kind, FailureKind::SignIn);
    assert_eq!(message, SIGN_IN);
}

#[test]
fn quota_is_a_limit_whatever_its_status_and_words() {
    let (message, failure) = judged(
        json!({ "code": -32003, "message": "Pay up", "data": { "service": "session", "errorName": "provider.quota", "status": 403, "retryAfterMs": 3_600_000 } }),
    );
    assert_eq!(message, "Pay up");
    assert_eq!(
        failure.unwrap(),
        Failure {
            kind: FailureKind::Limit,
            name: Some("provider.quota".into()),
            status: Some(403),
            resets_at: Some(3_601_000)
        }
    );
    assert_eq!(
        kind(json!({ "code": -32003, "message": "Enough" })),
        FailureKind::Limit
    );
}

#[test]
fn every_named_limit_is_one() {
    for name in LIMITS {
        assert_eq!(kind(session(name, 400)), FailureKind::Limit, "{name}");
    }
}

#[test]
fn named_errors_ignore_their_wording() {
    let mut error = session("provider.invalid-request", 400);
    error["message"] = json!("Internal error: bad quota field");
    assert_eq!(judged(error).0, "bad quota field");
    assert_eq!(
        kind(session("provider.invalid-request", 400)),
        FailureKind::Rejected
    );
    let mut error = session("provider.transport", 429);
    error["message"] = json!("Internal error: rate limit proxy down");
    assert_eq!(kind(error), FailureKind::Failed);
}

#[test]
fn unnamed_errors_keep_the_general_verdict() {
    assert_eq!(kind(session("unknown", 429)), FailureKind::Limit);
    assert_eq!(
        kind(json!({ "code": -32603, "message": "Internal error: usage limit reached" })),
        FailureKind::Limit
    );
    assert_eq!(
        kind(json!({ "code": -32603, "message": "Internal error: boom" })),
        FailureKind::Failed
    );
}

#[test]
fn a_command_error_loses_its_prefix() {
    let (message, failure) = judged(
        json!({ "code": -32603, "message": "Internal error: Usage: /goal <quota>", "data": { "service": "command", "errorName": "CommandExecutionError" } }),
    );
    assert_eq!(message, "Usage: /goal <quota>");
    assert_eq!(failure.unwrap().kind, FailureKind::Command);
}

#[test]
fn odd_values_are_left_out() {
    let mut error = session("provider.quota", 429);
    error["data"]["retryAfterMs"] = json!(1e18);
    assert_eq!(judged(error).1.unwrap().resets_at, None);
    let mut error = session("provider.transport", 500);
    error["data"]["retryAfterMs"] = json!(5000);
    assert_eq!(judged(error).1.unwrap().resets_at, None);
    assert_eq!(judged(session("not a name", 500)).1.unwrap().name, None);
}

#[test]
fn other_codes_pass_untouched() {
    for error in [
        json!({ "code": -32602, "message": "Invalid params: session not found: ses_1", "data": { "sessionId": "ses_1" } }),
        json!({ "code": -32002, "message": "gone" }),
    ] {
        let mut after = error.clone();
        judge(&mut after, 0);
        assert_eq!(after, error);
    }
}

#[test]
fn the_adapter_judges_prompt_errors_only() {
    let mut rig = Rig::new();
    let error = json!({ "code": -32603, "message": "Internal error: No paused goal to resume.", "data": { "service": "command", "errorName": "CommandExecutionError" } });
    rig.prompt(5, "hello");
    let out = rig.agent(json!({ "jsonrpc": "2.0", "id": 5, "error": error }));
    let reply = out.host.iter().find(|f| f["id"] == 5).unwrap();
    assert_eq!(reply["error"]["message"], "No paused goal to resume.");
    assert_eq!(reply["error"]["data"][VERDICT]["kind"], "command");
    rig.host(6, "session/list", json!({}));
    let out = rig.agent(json!({ "jsonrpc": "2.0", "id": 6, "error": error }));
    let reply = out.host.iter().find(|f| f["id"] == 6).unwrap();
    assert_eq!(reply["error"], error);
}
