use serde_json::{json, Value};

use super::*;
use crate::acp::codex_accounts::usage::usage_from_rate_limits;

fn read(extra: Value) -> CodexAccountUsage {
    let mut snapshot = json!({
        "limitId": "codex",
        "primary": { "usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1_800_000_000 }
    });
    for (key, value) in extra.as_object().unwrap() {
        snapshot[key] = value.clone();
    }
    usage_from_rate_limits("a", &json!({ "rateLimits": snapshot }), 1)
}

#[test]
fn a_read_without_extras_keeps_the_old_wire_shape() {
    let wire = serde_json::to_value(read(json!({ "credits": null }))).unwrap();
    assert!(wire.get("credits").is_none());
    assert!(wire.get("poolState").is_none());
    assert_eq!(wire["windows"][0]["meterId"], "primary");
    let old: CodexAccountUsage = serde_json::from_value(json!({
        "accountId": "a", "status": "ok", "planType": null, "checkedAt": 1, "message": null,
        "windows": [{ "kind": "session", "percent": 1.0, "resetsAt": null, "windowDurationMins": null }]
    }))
    .unwrap();
    assert_eq!((old.pool_state, old.credits), (None, None));
}

#[test]
fn the_pool_state_follows_the_backend() {
    let window = json!({ "usedPercent": 50 });
    let state = |allowed: Value, id: &str, reached: Value| {
        usage_from_rate_limits(
            "a",
            &json!({ "ordinaryUsageAllowed": allowed, "rateLimits": {
                "limitId": id, "primary": window, "rateLimitReachedType": reached } }),
            1,
        )
        .pool_state
    };
    assert_eq!(
        state(json!(true), "codex", Value::Null),
        Some(CodexPoolState::Available)
    );
    assert_eq!(
        state(json!(true), "codex", json!("rate_limit_reached")),
        Some(CodexPoolState::Exhausted)
    );
    assert_eq!(state(Value::Null, "codex", Value::Null), None);
    assert_eq!(state(json!(false), "gpt-mini", Value::Null), None);
}

#[test]
fn credits_cover_usage_only_while_they_can_be_spent() {
    let some = json!({ "hasCredits": true, "unlimited": false, "balance": "20" });
    assert!(read(json!({ "credits": some })).credits_cover());
    assert!(!read(
        json!({ "credits": { "hasCredits": false, "unlimited": false, "balance": "0" } })
    )
    .credits_cover());
    assert!(!read(json!({ "credits": some, "spendControlReached": true })).credits_cover());
    assert!(!read(json!({
        "credits": some, "rateLimitReachedType": "workspace_member_credits_depleted"
    }))
    .credits_cover());
    let unlimited =
        read(json!({ "credits": { "hasCredits": true, "unlimited": true, "balance": null } }));
    assert!(unlimited.credits_cover());
    assert!(unlimited.credits.unwrap().unlimited);
}

#[test]
fn both_sources_give_the_same_credits() {
    let probed = read(json!({
        "credits": { "hasCredits": true, "unlimited": false, "balance": "7.5" },
        "individualLimit": { "unit": "usd", "limit": "50", "used": "50", "remainingPercent": 0, "resetsAt": 1_800_000_000 },
        "spendControlReached": true
    }));
    let live = extras_from_quota(&json!({ "pools": [
        { "poolId": "codex", "state": "later", "meters": [] },
        { "poolId": "credits", "label": "Credits", "state": "exhausted", "meters": [
            { "meterId": "balance", "unit": "credits", "remaining": 7.5 },
            { "meterId": "spend_cap", "label": "Monthly spend limit", "window": "P1M", "unit": "USD",
              "used": 50, "limit": 50, "resetsAt": "2027-01-15T08:00:00+00:00", "status": "exceeded" }
        ] }
    ] }));
    assert_eq!(live.pool_state, Some(CodexPoolState::Unavailable));
    assert_eq!(live.credits, probed.credits);
    assert!(live.credits.unwrap().spend_cap.unwrap().reached);
}

#[test]
fn a_cap_alone_says_nothing_about_credits() {
    let usage =
        read(json!({ "individualLimit": { "limit": "unlimited", "used": "3", "resetsAt": 10 } }));
    let credits = usage.credits.unwrap();
    assert_eq!(credits.state, None);
    let cap = credits.spend_cap.unwrap();
    assert_eq!(
        (cap.unit.as_str(), cap.limit, cap.used),
        ("credits", None, Some(3.0))
    );
}

#[test]
fn credits_on_another_bucket_count() {
    let usage = usage_from_rate_limits(
        "a",
        &json!({
            "rateLimits": { "primary": { "usedPercent": 5 } },
            "rateLimitsByLimitId": { "other": { "credits": { "hasCredits": true, "unlimited": false, "balance": "1" } } }
        }),
        1,
    );
    assert!(usage.credits_cover());
}

#[test]
fn a_live_report_keeps_what_it_leaves_out() {
    let mut known =
        read(json!({ "credits": { "hasCredits": true, "unlimited": true, "balance": null } }));
    known.pool_state = Some(CodexPoolState::Available);
    let kept = merge_live(Some(&known), QuotaExtras::default(), true);
    assert_eq!(kept.pool_state, known.pool_state);
    assert_eq!(kept.credits, known.credits);
    assert_eq!(
        merge_live(Some(&known), QuotaExtras::default(), false).pool_state,
        None
    );
    let live = extras_from_quota(
        &json!({ "pools": [{ "poolId": "credits", "state": "available", "meters": [] }] }),
    );
    assert_eq!(merge_live(Some(&known), live, false).credits, known.credits);
}
