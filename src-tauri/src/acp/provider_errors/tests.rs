use serde_json::json;

use super::*;

fn rpc(code: i32, message: &str, data: Option<Value>) -> AcpErrorDetail {
    AcpErrorDetail {
        message: message.to_string(),
        code: Some(code),
        data,
        rpc_message_len: None,
        timed_out: false,
        connection_closed: false,
        in_circles: None,
    }
}

/// Provider failures as agents report them, and the verdict each earns.
#[test]
fn classification_table() {
    use ProviderErrorKind::{QuotaExceeded, RequestRejected, SessionLimit};
    let cases: Vec<(&str, AcpErrorDetail, Option<ProviderErrorKind>)> = vec![
        (
            "claude session limit with rate_limit kind",
            rpc(
                -32603,
                "Internal error: You've hit your session limit · resets 8:20pm",
                Some(json!({ "errorKind": "rate_limit" })),
            ),
            Some(SessionLimit),
        ),
        (
            "codex rate_limited kind",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "errorKind": "rate_limited" })),
            ),
            Some(QuotaExceeded),
        ),
        (
            "codex quota_exhausted kind",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "errorKind": "quota_exhausted" })),
            ),
            Some(QuotaExceeded),
        ),
        (
            "codex usageLimitExceeded info",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "codexErrorInfo": "usageLimitExceeded" })),
            ),
            Some(QuotaExceeded),
        ),
        (
            "claude billing error",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "errorKind": "billing_error" })),
            ),
            Some(QuotaExceeded),
        ),
        (
            "claude rate limit kind",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "errorKind": "rate_limit" })),
            ),
            Some(QuotaExceeded),
        ),
        (
            "claude invalid request kind",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "errorKind": "invalid_request" })),
            ),
            Some(RequestRejected),
        ),
        (
            "http 429 in data",
            rpc(-32603, "Internal error", Some(json!({ "status": 429 }))),
            Some(QuotaExceeded),
        ),
        (
            "http 402 as numeric string",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "statusCode": "402" })),
            ),
            Some(QuotaExceeded),
        ),
        (
            "http 400 nested under error",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "error": { "status": 400 } })),
            ),
            Some(RequestRejected),
        ),
        (
            "http 422 in data",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "http_status": 422 })),
            ),
            Some(RequestRejected),
        ),
        (
            "429 in message",
            rpc(
                -32603,
                "API Error: 429 {\"type\":\"rate_limit_error\"}",
                None,
            ),
            Some(QuotaExceeded),
        ),
        (
            "api error status in message",
            rpc(
                -32603,
                "API Error: 400 {\"type\":\"invalid_request_error\"}",
                None,
            ),
            Some(RequestRejected),
        ),
        (
            "bare status in message is not a rejection",
            rpc(-32603, "request failed with status code 400", None),
            None,
        ),
        (
            "usage limit wording",
            rpc(
                -32603,
                "You have reached your usage limit for this period",
                None,
            ),
            Some(QuotaExceeded),
        ),
        (
            "quota wording",
            rpc(
                -32603,
                "You exceeded your current quota, please check your plan",
                None,
            ),
            Some(QuotaExceeded),
        ),
        (
            "too many requests wording",
            rpc(-32603, "Too many requests", None),
            Some(QuotaExceeded),
        ),
        (
            "insufficient credit wording",
            rpc(-32603, "insufficient credit", None),
            Some(QuotaExceeded),
        ),
        (
            "session limit wording",
            rpc(-32603, "session limit reached", None),
            Some(SessionLimit),
        ),
        // Never a provider failure.
        (
            "auth required stays auth",
            rpc(-32000, "Authentication required", None),
            None,
        ),
        (
            "401 is authentication",
            rpc(-32603, "Internal error", Some(json!({ "status": 401 }))),
            None,
        ),
        (
            "403 is authentication",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "status": 403, "errorKind": "rate_limit" })),
            ),
            None,
        ),
        (
            "authentication_failed kind",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "errorKind": "authentication_failed" })),
            ),
            None,
        ),
        (
            "server error",
            rpc(-32603, "Internal error", Some(json!({ "status": 503 }))),
            None,
        ),
        (
            "request timeout",
            rpc(-32603, "status 408 request timeout", None),
            None,
        ),
        (
            "disk quota is not a provider quota",
            rpc(-32603, "Disk quota exceeded writing /tmp/x", None),
            None,
        ),
        (
            "bare internal error",
            rpc(-32603, "Internal error", None),
            None,
        ),
        (
            "unrelated digits",
            rpc(-32603, "status was fine but 404 rows changed", None),
            None,
        ),
        (
            "url is not a status",
            rpc(-32603, "failed to fetch http://localhost:8404/x", None),
            None,
        ),
        (
            "unknown data shape",
            rpc(
                -32603,
                "Internal error",
                Some(json!({ "status": { "nested": 429 } })),
            ),
            None,
        ),
        (
            "plain string without a code",
            AcpErrorDetail::from("rate limit exceeded".to_string()),
            None,
        ),
    ];
    for (name, detail, expected) in cases {
        assert_eq!(classify_provider_error(&detail), expected, "{name}");
    }
}

#[test]
fn timeout_and_closed_transport_are_never_provider_failures() {
    let mut detail = rpc(-32603, "rate limit", Some(json!({ "status": 429 })));
    detail.timed_out = true;
    assert_eq!(classify_provider_error(&detail), None);
    detail.timed_out = false;
    detail.connection_closed = true;
    assert_eq!(classify_provider_error(&detail), None);
}

#[test]
fn oauth_refresh_lock_error_is_recognized() {
    let claude_lock = rpc(
        -32603,
        "Internal error: Failed to refresh OAuth token: another Claude Code process is \
         refreshing it or exited mid-refresh. This is usually transient; retry in a minute, \
         and if it persists close other Claude Code processes or sign in again",
        Some(json!({ "errorKind": "server_error" })),
    );
    assert!(is_oauth_refresh_lock_error(&claude_lock));
    // Budget exhaustion keeps the agent's own wording untagged.
    assert_eq!(classify_provider_error(&claude_lock), None);

    // Redacted copy (secret masking can turn `token: another` into `token: [redacted]`).
    assert!(is_oauth_refresh_lock_error(&rpc(
        -32603,
        "Internal error: Failed to refresh OAuth token: [redacted] Claude Code process is \
         refreshing it or exited mid-refresh",
        Some(json!({ "errorKind": "server_error" })),
    )));

    // Wording fragments that can stand alone.
    assert!(is_oauth_refresh_lock_error(&rpc(
        -32603,
        "exited mid-refresh",
        None
    )));
    assert!(is_oauth_refresh_lock_error(&rpc(
        -32000,
        "Failed to refresh OAuth token: another Claude Code process is refreshing it",
        None
    )));
    assert!(is_oauth_refresh_lock_error(&rpc(
        -32603,
        "EPERM mkdir ~/.claude/.oauth_refresh.lock",
        None
    )));
    assert!(is_oauth_refresh_lock_error(&rpc(
        -32603,
        "Failed to refresh OAuth token while token is refreshing",
        None
    )));

    // Real JSON-RPC error whose lock wording arrives in `data` (Display merges data into message).
    let rpc_with_data = agent_client_protocol::Error::internal_error().data(json!({
        "errorKind": "server_error",
        "details": "Failed to refresh OAuth token: another Claude Code process is refreshing it"
    }));
    assert!(is_oauth_refresh_lock_error(&AcpErrorDetail::from(
        &rpc_with_data
    )));
}

#[test]
fn oauth_refresh_lock_error_rejects_non_rpc_and_unrelated_errors() {
    let matched = rpc(-32603, "another Claude Code process is refreshing it", None);
    let mut timed_out = matched.clone();
    timed_out.timed_out = true;
    assert!(!is_oauth_refresh_lock_error(&timed_out));

    let mut closed = matched.clone();
    closed.connection_closed = true;
    assert!(!is_oauth_refresh_lock_error(&closed));

    let mut no_code = matched;
    no_code.code = None;
    assert!(!is_oauth_refresh_lock_error(&no_code));

    assert!(!is_oauth_refresh_lock_error(&AcpErrorDetail::from(
        "another Claude Code process is refreshing it".to_string()
    )));

    // Unrelated -32603 errors (revoked token, invalid_grant, provider limits, generic error).
    for message in [
        "OAuth refresh token is no longer valid; run /login",
        "Failed to refresh OAuth token: invalid_grant",
        "Failed to refresh OAuth token: 401 Unauthorized",
        "Internal error",
        "You've hit your session limit",
    ] {
        assert!(
            !is_oauth_refresh_lock_error(&rpc(-32603, message, None)),
            "should not match: {message}"
        );
    }
}

#[test]
fn tag_round_trips_through_split() {
    for kind in ProviderErrorKind::ALL {
        let detail = match kind {
            ProviderErrorKind::QuotaExceeded => rpc(-32603, "x", Some(json!({ "status": 429 }))),
            ProviderErrorKind::SessionLimit => rpc(-32603, "session limit", None),
            ProviderErrorKind::RequestRejected => rpc(-32603, "x", Some(json!({ "status": 400 }))),
            ProviderErrorKind::WentInCircles => AcpErrorDetail::went_in_circles(7),
        };
        let tagged = tag_provider_error(&detail);
        assert!(tagged.starts_with(kind.prefix()));
        let (split_kind, message) = split_provider_tag(&tagged).expect("tagged");
        assert_eq!(split_kind, kind);
        assert_eq!(message, detail.message);
        let is_it = kind == ProviderErrorKind::WentInCircles;
        assert_eq!(in_circles(&tagged), is_it.then_some(7));
        assert!(!(is_it && ProviderErrorKind::is_limit(kind.code())));
    }
}

#[test]
fn untagged_errors_pass_through_verbatim() {
    let detail = rpc(-32603, "Internal error", None);
    assert_eq!(tag_provider_error(&detail), "Internal error");
    assert_eq!(split_provider_tag("Internal error"), None);
    assert_eq!(
        split_provider_tag("ACP_PROVIDER_QUOTA_EXCEEDED no colon"),
        None
    );
}

#[test]
fn wire_codes_match_the_reserved_ws_codes() {
    use crate::web::ws::WsErrorCode;
    assert_eq!(
        ProviderErrorKind::QuotaExceeded.code(),
        WsErrorCode::ProviderQuotaExceeded.as_str()
    );
    assert_eq!(
        ProviderErrorKind::SessionLimit.code(),
        WsErrorCode::ProviderSessionLimit.as_str()
    );
    assert_eq!(
        ProviderErrorKind::RequestRejected.code(),
        WsErrorCode::ProviderRequestRejected.as_str()
    );
}

/// The ACP quota error code, which codex-acp 2.14+ answers a spent plan with.
#[test]
fn the_acp_quota_code_is_a_quota_failure_whatever_it_says() {
    for detail in [
        rpc(-32003, "Your organization reached its spend cap.", None),
        rpc(
            -32003,
            "Try again later.",
            Some(
                json!({ "poolId": "codex", "meterId": "primary", "resetsAt": "2099-01-01T00:00:00.000Z" }),
            ),
        ),
    ] {
        assert_eq!(
            classify_provider_error(&detail),
            Some(ProviderErrorKind::QuotaExceeded),
            "{}",
            detail.message
        );
    }
}
