use serde_json::json;

use super::*;
use crate::acp::claude_accounts::usage::{
    claude_rate_limit, parse_probe_output, ClaudeUsageStatus,
};

/// 2027-01-01T00:00:00Z.
const AT: i64 = 1_798_761_600;
const LATER: i64 = AT + 86_400;

fn error(limit: Value) -> Value {
    json!({ "errorKind": "rate_limit", "rateLimit": limit })
}

fn rejected() -> Value {
    json!({ "status": "rejected", "resetsAt": AT, "rateLimitType": "five_hour", "utilization": 1.0 })
}

#[test]
fn the_top_level_reset_and_meter_win() {
    let mut data = error(rejected());
    data["resetsAt"] = json!("2027-01-02T00:00:00.000Z");
    data["poolId"] = json!("plan");
    data["meterId"] = json!("seven_day");
    let limit = limit_of_error(Some(-32003), Some(&data)).unwrap();
    assert_eq!(limit.resets_at, Some(LATER));
    assert_eq!(limit.kind.as_deref(), Some("seven_day"));
    assert_eq!(limit.percent, None);
}

#[test]
fn a_models_pool_keeps_the_kind_claude_named() {
    let mut data =
        error(json!({ "status": "rejected", "resetsAt": AT, "rateLimitType": "seven_day_opus" }));
    data["resetsAt"] = json!("2027-01-01T00:00:00.000Z");
    data["poolId"] = json!("seven_day_opus");
    data["meterId"] = json!("seven_day");
    let limit = limit_of_error(Some(-32003), Some(&data)).unwrap();
    assert_eq!(limit.kind.as_deref(), Some("seven_day_opus"));
}

#[test]
fn without_a_readable_top_level_reset_the_rate_limits_own_counts() {
    let mut data = error(rejected());
    for code in [-32003, -32603] {
        let limit = limit_of_error(Some(code), Some(&data)).unwrap();
        assert_eq!(limit.resets_at, Some(AT));
    }
    data["resetsAt"] = json!("soon");
    let limit = limit_of_error(Some(-32003), Some(&data)).unwrap();
    assert_eq!(limit.resets_at, Some(AT));
}

#[test]
fn other_errors_and_limits_that_do_not_block_name_none() {
    let good = error(rejected());
    assert!(limit_of_error(Some(-32000), Some(&good)).is_none());
    assert!(limit_of_error(None, Some(&good)).is_none());
    assert!(limit_of_error(Some(-32003), None).is_none());
    for data in [
        json!("text"),
        json!({ "errorKind": "rate_limit" }),
        json!({ "errorKind": "server_error", "rateLimit": rejected() }),
        error(json!({ "status": "allowed", "resetsAt": AT })),
        error(json!({ "status": "rejected", "overageStatus": "allowed" })),
        error(json!({ "status": "rejected", "overageInUse": true })),
    ] {
        assert!(
            limit_of_error(Some(-32603), Some(&data)).is_none(),
            "{data}"
        );
    }
}

#[test]
fn a_later_rejected_plan_window_extends_the_reported_limit() {
    let mut info = rejected();
    info["unifiedWindows"] = json!({
        "five_hour": { "utilization": 1, "resetsAt": AT, "status": "rejected" },
        "seven_day": { "utilization": 1, "resetsAt": LATER, "status": "rejected" },
        "seven_day_opus": { "utilization": 1, "resetsAt": LATER + 99, "status": "rejected" },
    });
    let read = |info: &Value| {
        let meta = json!({ "_claude/rateLimit": info });
        claude_rate_limit(meta.as_object()).unwrap()
    };
    let limit = read(&info);
    assert_eq!(limit.resets_at, Some(LATER));
    assert_eq!(limit.kind.as_deref(), Some("seven_day"));

    info["unifiedWindows"]["seven_day"]["status"] = json!("allowed");
    assert_eq!(read(&info).resets_at, Some(AT));
    info["unifiedWindows"] = json!("odd");
    assert_eq!(read(&info).resets_at, Some(AT));
}

#[test]
fn only_a_later_reset_extends_a_reported_limit() {
    let limit = |at: Option<i64>| ClaudeRateLimit {
        status: "rejected".into(),
        resets_at: at,
        kind: None,
        percent: None,
        overage_in_use: false,
    };
    assert!(!extends(&limit(Some(AT)), &limit(Some(AT + 1))));
    assert!(!extends(&limit(Some(LATER)), &limit(Some(AT))));
    assert!(!extends(&limit(Some(AT)), &limit(None)));
    assert!(extends(&limit(Some(AT)), &limit(Some(LATER))));
    assert!(extends(&limit(None), &limit(Some(AT))));
}

fn rows(windows: &[ClaudeUsageWindow]) -> Vec<(&str, Option<&str>, f64)> {
    windows
        .iter()
        .map(|w| (w.kind.as_str(), w.scope.as_deref(), w.percent))
        .collect()
}

#[test]
fn available_limits_that_were_not_read_are_an_error() {
    for reply in [
        r#"{"subscription_type":"max","rate_limits_available":true,"rate_limits":null}"#,
        r#"{"subscription_type":"max","rate_limits_available":true}"#,
    ] {
        let usage = parse_probe_output("a1", reply, 0);
        assert_eq!(usage.status, ClaudeUsageStatus::Error);
        assert!(usage.message.is_some());
    }
    let usage = parse_probe_output(
        "a1",
        r#"{"rate_limits_available":true,"rate_limits":{}}"#,
        0,
    );
    assert_eq!(usage.status, ClaudeUsageStatus::Ok);
}

#[test]
fn model_scoped_windows_replace_the_opus_and_sonnet_fields() {
    let read = |scoped: Value| {
        let reply = json!({ "rate_limits_available": true, "rate_limits": {
            "seven_day": { "utilization": 45, "resets_at": null },
            "seven_day_opus": { "utilization": 5, "resets_at": null },
            "model_scoped": scoped } });
        parse_probe_output("a1", &reply.to_string(), 0).windows
    };
    let windows = read(json!([
        { "display_name": "Fable", "utilization": 67, "resets_at": "2027-01-01T00:00:00Z" },
        { "display_name": "Idle", "utilization": null, "resets_at": null },
        { "utilization": 3 },
    ]));
    assert_eq!(
        rows(&windows),
        vec![
            ("weekly_all", None, 45.0),
            ("weekly_scoped", Some("Fable"), 67.0)
        ]
    );
    assert_eq!(
        windows[1].resets_at.as_deref(),
        Some("2027-01-01T00:00:00Z")
    );
    for none in [json!([]), Value::Null] {
        assert_eq!(rows(&read(none))[1], ("weekly_scoped", Some("Opus"), 5.0));
    }
}

#[test]
fn a_limits_list_gains_only_the_model_scoped_windows_it_lacks() {
    let reply = json!({ "rate_limits_available": true, "rate_limits": {
        "limits": [{ "kind": "weekly_scoped", "group": "weekly", "percent": 10, "scope": { "model": { "display_name": "Fable" } } }],
        "model_scoped": [
            { "display_name": "Fable", "utilization": 11, "resets_at": null },
            { "display_name": "Opus", "utilization": 20, "resets_at": null } ] } });
    let windows = parse_probe_output("a1", &reply.to_string(), 0).windows;
    assert_eq!(
        rows(&windows),
        vec![
            ("weekly_scoped", Some("Fable"), 10.0),
            ("weekly_scoped", Some("Opus"), 20.0)
        ]
    );
}

#[test]
fn a_quota_report_becomes_windows() {
    let windows = windows_from_quota(&json!({ "pools": [
        { "poolId": "plan", "meters": [
            { "meterId": "five_hour", "usedPercent": 20.5, "resetsAt": "2027-01-01T00:00:00.000Z", "status": "ok" },
            { "meterId": "seven_day", "status": "exceeded" },
            { "meterId": "seven_day_overage_included", "usedPercent": 90 } ] },
        { "poolId": "seven_day_fable", "label": "Fable weekly", "meters": [{ "meterId": "seven_day", "usedPercent": 67 }] },
        { "poolId": "seven_day_opus", "label": "me@example.com weekly", "meters": [{ "meterId": "seven_day", "usedPercent": 1, "resetsAt": "me@example.com" }] },
        { "poolId": "seven_day_me@x", "meters": [{ "meterId": "seven_day", "usedPercent": 1 }] },
        { "poolId": "extra_usage", "meters": [{ "meterId": "monthly_cap", "usedPercent": 25 }] },
        { "poolId": "codex", "meters": [{ "meterId": "primary", "usedPercent": 25 }] },
    ] }));
    assert_eq!(
        rows(&windows),
        vec![
            ("session", None, 20.5),
            ("weekly_all", None, 100.0),
            ("weekly_scoped", Some("Fable"), 67.0),
            ("weekly_scoped", Some("Opus"), 1.0),
        ]
    );
    assert_eq!(
        windows[0].resets_at.as_deref(),
        Some("2027-01-01T00:00:00Z")
    );
    assert_eq!(windows[3].resets_at, None);
    let bare = json!({ "pools": [{ "poolId": "plan", "meters": [{ "meterId": "five_hour", "status": "ok" }] }] });
    assert!(windows_from_quota(&bare).is_empty());
    assert!(windows_from_quota(&json!({ "pools": 3 })).is_empty());
}

#[test]
fn merging_keeps_other_windows_and_the_higher_share() {
    let w = |kind: &str, percent: f64, at: &str| ClaudeUsageWindow {
        kind: kind.into(),
        group: None,
        scope: None,
        percent,
        resets_at: Some(at.into()),
        severity: None,
    };
    let known = vec![
        w("session", 40.0, "2026-12-31T23:59:59.78+00:00"),
        w("weekly_all", 10.0, "2027-01-02T00:00:00Z"),
    ];
    for same in [30.0, 40.0, 40.4] {
        let merged = merge_windows(&known, vec![w("session", same, "2027-01-01T00:00:00Z")]);
        assert_eq!(merged, known);
    }
    let merged = merge_windows(&known, vec![w("session", 50.0, "2027-01-01T00:00:00Z")]);
    assert_eq!(
        merged[0],
        w("session", 50.0, "2026-12-31T23:59:59.78+00:00")
    );
    assert_eq!(merged[1], known[1]);
    let next = w("session", 2.0, "2027-01-01T05:00:00Z");
    assert_eq!(merge_windows(&known, vec![next.clone()])[0], next);
}

#[test]
fn an_auth_report_keeps_only_kind_and_plan() {
    let max = Some(LiveAuth::SignedIn {
        kind: LiveAuthKind::Account,
        plan: Some("max"),
    });
    assert_eq!(
        LiveAuth::of_update(&json!({ "state": "authenticated", "accounts": [{
            "label": "Claude Max", "active": true, "email": "me@example.com",
            "_meta": { "claudeCode": { "kind": "account", "plan": "Claude Max" } } }] })),
        max
    );
    assert_eq!(
        LiveAuth::of_legacy_update(&json!({ "authStatus": { "kind": "account", "label": "x",
            "account": { "plan": "max", "email": "me@example.com" } } })),
        max
    );
    assert_eq!(
        LiveAuth::of_update(&json!({ "state": "unauthenticated" })),
        Some(LiveAuth::SignedOut)
    );
    assert_eq!(
        LiveAuth::of_legacy_update(&json!({ "authStatus": { "kind": "none" } })),
        Some(LiveAuth::SignedOut)
    );
    assert_eq!(LiveAuth::of_update(&json!({ "state": "unknown" })), None);
    assert_eq!(LiveAuth::of_update(&Value::Null), None);
    assert_eq!(
        LiveAuth::of_legacy_update(&json!({ "authStatus": { "kind": "account",
            "account": { "plan": "me@example.com" } } })),
        Some(LiveAuth::SignedIn {
            kind: LiveAuthKind::Account,
            plan: None
        })
    );
}
