use serde_json::json;

use super::*;
use crate::acp::codex_accounts::usage::usage_from_rate_limits;

const NOW: i64 = 1_800_000_000;
const SOON: i64 = NOW + 3600;
const LATER: i64 = NOW + 86_400;

fn iso(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0)
        .unwrap()
        .to_rfc3339()
}

fn usage(primary: u32, secondary: u32, extra: Value) -> CodexAccountUsage {
    let mut limits = json!({
        "primary": { "usedPercent": primary, "windowDurationMins": 300, "resetsAt": SOON },
        "secondary": { "usedPercent": secondary, "windowDurationMins": 10_080, "resetsAt": LATER }
    });
    for (key, value) in extra.as_object().unwrap() {
        limits[key] = value.clone();
    }
    usage_from_rate_limits("a", &json!({ "rateLimits": limits }), NOW * 1000)
}

fn named(pool: &str, meter: Option<&str>, reset: Option<i64>) -> Named {
    Named::from_data(&json!({ "poolId": pool, "meterId": meter, "resetsAt": reset.map(iso) }))
}

fn resolved(reset: Option<i64>, window: Option<&str>) -> Resolved {
    Resolved {
        resets_at: reset,
        window: window.map(str::to_string),
    }
}

#[test]
fn the_latest_full_window_blocks() {
    let both = usage(100, 100, json!({}));
    assert_eq!(
        resolve(&Named::default(), Some(&both), NOW),
        resolved(Some(LATER), Some("weekly"))
    );
    let short = usage(100, 20, json!({}));
    assert_eq!(
        resolve(&Named::default(), Some(&short), NOW),
        resolved(Some(SOON), Some("session"))
    );
}

#[test]
fn the_error_names_the_reset_and_the_window() {
    let both = usage(100, 100, json!({}));
    let said = named("codex", Some("primary"), Some(SOON + 5));
    assert_eq!(
        resolve(&said, Some(&both), NOW),
        resolved(Some(SOON + 5), Some("session"))
    );
    // Without a meter the window with that reset is meant.
    let said = named("codex", None, Some(SOON));
    assert_eq!(
        resolve(&said, Some(&both), NOW),
        resolved(Some(SOON), Some("session"))
    );
    assert_eq!(resolve(&said, None, NOW), resolved(Some(SOON), None));
    // A meter without a reset takes the reset from the read.
    let said = named("codex", Some("primary"), None);
    assert_eq!(
        resolve(&said, Some(&both), NOW),
        resolved(Some(LATER), Some("session"))
    );
}

#[test]
fn other_pools_are_not_named_after_a_plan_window() {
    let full = usage(100, 20, json!({}));
    let cap = named("credits", Some("spend_cap"), Some(LATER));
    assert_eq!(
        resolve(&cap, Some(&full), NOW),
        resolved(Some(LATER), Some("monthly"))
    );
    let model = named("gpt-mini", Some("primary"), Some(LATER));
    assert_eq!(
        resolve(&model, Some(&full), NOW),
        resolved(Some(LATER), None)
    );
}

#[test]
fn passed_resets_are_not_used() {
    let full = usage(100, 60, json!({}));
    let said = named("codex", None, Some(NOW - 10));
    assert_eq!(
        resolve(&said, Some(&full), SOON),
        resolved(Some(LATER), Some("weekly"))
    );
    assert_eq!(resolve(&said, Some(&full), LATER), resolved(None, None));
    let unused = usage(0, 0, json!({}));
    assert_eq!(
        resolve(&Named::default(), Some(&unused), NOW),
        resolved(None, None)
    );
}

#[test]
fn exhaustion_needs_a_full_window_or_a_spent_pool_and_no_credits() {
    assert!(!confirms_exhaustion(None, NOW));
    assert!(!confirms_exhaustion(Some(&usage(99, 10, json!({}))), NOW));
    assert!(confirms_exhaustion(Some(&usage(100, 10, json!({}))), NOW));
    assert!(!confirms_exhaustion(Some(&usage(100, 10, json!({}))), SOON));
    let spent = usage(
        99,
        10,
        json!({ "rateLimitReachedType": "rate_limit_reached" }),
    );
    assert!(confirms_exhaustion(Some(&spent), NOW));
    let paid = usage(
        100,
        10,
        json!({ "credits": { "hasCredits": true, "unlimited": false, "balance": "5" } }),
    );
    assert!(!confirms_exhaustion(Some(&paid), NOW));
}

#[test]
fn only_an_older_read_that_shows_room_is_read_again() {
    let room = usage(90, 10, json!({}));
    let after = NOW * 1000 + 1;
    assert!(needs_fresh_read(&Named::default(), Some(&room), after));
    assert!(!needs_fresh_read(
        &Named::default(),
        Some(&room),
        NOW * 1000
    ));
    assert!(!needs_fresh_read(
        &named("codex", None, Some(SOON)),
        Some(&room),
        after
    ));
    assert!(!needs_fresh_read(
        &Named::default(),
        Some(&usage(100, 10, json!({}))),
        after
    ));
    assert!(!needs_fresh_read(&Named::default(), None, after));
}
