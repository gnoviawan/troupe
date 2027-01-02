use super::*;
use crate::settings::accounts::Provider;
use crate::settings::limits::{display_limit, is_at_limit, is_near_limit};

const NOW: f64 = 1_700_000_000_000.0;
const SOON: &str = "2099-01-01T00:00:00Z";
const SOON_S: f64 = 4_070_908_800.0;
const LATER: &str = "2099-01-02T00:00:00Z";
const LATER_S: f64 = SOON_S + 86_400.0;

fn usage(session: u32, weekly: u32) -> Value {
    json!({ "status": "ok", "windows": [
        { "kind": "session", "meterId": "primary", "percent": session, "resetsAt": SOON },
        { "kind": "weekly", "meterId": "secondary", "percent": weekly, "resetsAt": LATER },
    ] })
}

fn with_credits(mut usage: Value, state: &str) -> Value {
    usage["credits"] = json!({ "state": state, "unlimited": false, "balance": 5.0 });
    usage
}

fn refusal(data: Value) -> Value {
    let mut limit = json!({ "status": "rejected", "resetsAt": null, "kind": null, "percent": null, "overageInUse": false });
    carry_quota_error(&mut limit, Some(-32003.0), Some(&data));
    limit
}

#[test]
fn without_the_new_inputs_it_shows_what_display_limit_shows() {
    let lives = [
        None,
        Some(json!({ "status": "rejected" })),
        Some(json!({ "status": "rejected", "kind": "five_hour" })),
        Some(json!({ "status": "rejected", "kind": "seven_day", "percent": 90 })),
        Some(json!({ "status": "rejected", "resetsAt": 100 })),
        Some(json!({ "status": "allowed_warning" })),
    ];
    let reads = [None, Some(usage(10, 20)), Some(usage(85, 40)), Some(usage(90, 90)), Some(usage(100, 50)), Some(usage(50, 100)), Some(json!({ "status": "error" }))];
    for live in &lives {
        for read in &reads {
            let got = codex_limit(live.as_ref(), read.as_ref(), NOW).map(|c| c.limit);
            assert_eq!(got, display_limit(Provider::Codex, live.as_ref(), read.as_ref(), NOW), "{live:?} {read:?}");
        }
    }
}

#[test]
fn credits_turn_a_full_window_into_a_warning() {
    let paid = with_credits(usage(100, 40), "available");
    let shown = codex_limit(None, Some(&paid), NOW).expect("a warning");
    assert!(shown.on_credits && shown.from_usage);
    assert!(!is_at_limit(Provider::Codex, &shown.limit));
    assert!(is_near_limit(&shown.limit));
    for state in ["exhausted", "unavailable"] {
        let spent = with_credits(usage(100, 40), state);
        assert!(is_at_limit(Provider::Codex, &codex_limit(None, Some(&spent), NOW).expect("a notice").limit));
    }
    assert!(!codex_limit(None, Some(&with_credits(usage(90, 40), "available")), NOW).expect("a warning").on_credits);
    // A refused turn is proof that credits did not cover it.
    let refused = codex_limit(Some(&json!({ "status": "rejected" })), Some(&paid), NOW).expect("a notice");
    assert!(is_at_limit(Provider::Codex, &refused.limit) && !refused.from_usage);
}

#[test]
fn several_full_windows_wait_for_the_latest_reset() {
    let both = usage(100, 100);
    for live in [None, Some(json!({ "status": "rejected" }))] {
        let shown = codex_limit(live.as_ref(), Some(&both), NOW).expect("a notice").limit;
        assert_eq!((shown.resets_at, shown.kind.as_deref()), (Some(LATER_S), Some("seven_day")));
    }
    let mut unknown = usage(100, 100);
    unknown["windows"][0]["resetsAt"] = Value::Null;
    assert_eq!(codex_limit(None, Some(&unknown), NOW).expect("a notice").limit.resets_at, Some(LATER_S));
}

#[test]
fn the_reset_and_meter_of_the_error_win() {
    let both = usage(100, 100);
    let live = refusal(json!({ "errorKind": "quota_exhausted", "poolId": "codex", "meterId": "primary", "resetsAt": "2099-01-01T00:10:00.000Z" }));
    let shown = codex_limit(Some(&live), Some(&both), NOW).expect("a notice").limit;
    assert_eq!((shown.resets_at, shown.kind.as_deref()), (Some(SOON_S + 600.0), Some("five_hour")));
    let live = refusal(json!({ "errorKind": "quota_exhausted", "resetsAt": SOON }));
    assert_eq!(codex_limit(Some(&live), Some(&both), NOW).expect("a notice").limit.kind.as_deref(), Some("five_hour"));
    let live = refusal(json!({ "errorKind": "quota_exhausted", "poolId": "credits", "meterId": "spend_cap", "resetsAt": SOON }));
    assert_eq!(codex_limit(Some(&live), Some(&both), NOW).expect("a notice").limit.kind.as_deref(), Some("monthly"));
    let live = refusal(json!({ "errorKind": "quota_exhausted", "poolId": "gpt-mini", "meterId": "primary", "resetsAt": SOON }));
    assert_eq!(codex_limit(Some(&live), Some(&both), NOW).expect("a notice").limit.kind, None);
}

#[test]
fn other_errors_carry_nothing() {
    let before = json!({ "status": "rejected", "resetsAt": null });
    let data = json!({ "errorKind": "quota_exhausted", "resetsAt": SOON, "poolId": "codex" });
    let mut limit = before.clone();
    carry_quota_error(&mut limit, Some(-32603.0), Some(&data));
    carry_quota_error(&mut limit, Some(-32003.0), Some(&json!({ "resetsAt": SOON })));
    carry_quota_error(&mut limit, Some(-32003.0), None);
    carry_quota_error(&mut limit, Some(-32003.0), Some(&json!({ "errorKind": "quota_exhausted", "resetsAt": "soon" })));
    assert_eq!(limit, before);
}

#[test]
fn a_dismissal_is_per_account_and_credits_have_words() {
    let limit = codex_limit(None, Some(&usage(100, 0)), NOW).expect("a notice").limit;
    assert_ne!(notice_dismiss_key("c", "a", &limit), notice_dismiss_key("c", "b", &limit));
    assert_eq!(credits_body(Some("Resets in 2h.".into())), "Resets in 2h. Credits cover more use.");
    assert_eq!(credits_body(None), "Credits cover more use.");
}
