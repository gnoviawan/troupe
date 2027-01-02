use serde_json::json;

use super::*;

fn limit(v: Value) -> RateLimit {
    RateLimit::from_value(&v).expect("a limit")
}

#[test]
fn near_and_at_the_limit() {
    assert!(is_near_limit(&limit(json!({ "status": "allowed_warning" }))));
    assert!(is_near_limit(&limit(json!({ "status": "allowed", "percent": 80 }))));
    assert!(!is_near_limit(&limit(json!({ "status": "allowed", "percent": 79 }))));
    let rejected = limit(json!({ "status": "rejected", "overageInUse": true }));
    assert!(!is_at_limit(Provider::Claude, &rejected), "paid overage carries a Claude turn");
    assert!(is_at_limit(Provider::Codex, &rejected), "Codex has no overage");
}

#[test]
fn window_names_follow_the_provider() {
    let opus = limit(json!({ "status": "rejected", "kind": "seven_day_opus" }));
    assert_eq!(window_name(Provider::Claude, &opus), "Opus weekly");
    assert_eq!(window_name(Provider::Codex, &opus), "usage");
    let session = limit(json!({ "status": "rejected", "kind": "session" }));
    assert_eq!(window_name(Provider::Codex, &session), "5-hour");
    assert_eq!(window_name(Provider::Claude, &session), "usage");
}

#[test]
fn codex_shows_the_probe_window_from_80_percent_and_a_rejected_turn_first() {
    let now = 1_700_000_000_000.0;
    let usage = json!({ "status": "ok", "windows": [
        { "kind": "session", "percent": 85, "resetsAt": "2099-01-01T00:00:00Z" },
        { "kind": "weekly", "percent": 40 },
    ] });
    let shown = display_limit(Provider::Codex, None, Some(&usage), now).expect("a warning");
    assert_eq!(shown.status, "allowed_warning");
    assert_eq!(shown.kind.as_deref(), Some("five_hour"));
    assert_eq!(shown.resets_at, Some(4_070_908_800.0));
    let calm = json!({ "status": "ok", "windows": [{ "kind": "session", "percent": 50 }] });
    assert_eq!(display_limit(Provider::Codex, None, Some(&calm), now), None);
    let live = json!({ "status": "rejected" });
    let shown = display_limit(Provider::Codex, Some(&live), Some(&usage), now).expect("rejected");
    assert_eq!((shown.status.as_str(), shown.percent), ("rejected", Some(85.0)), "the probe fills what the turn did not say");
}

#[test]
fn antigravity_shows_only_a_rejected_turn() {
    let warning = json!({ "status": "allowed_warning", "percent": 90 });
    assert_eq!(display_limit(Provider::Antigravity, Some(&warning), None, 0.0), None);
    let rejected = json!({ "status": "rejected", "resetsAt": 100 });
    let shown = display_limit(Provider::Antigravity, Some(&rejected), None, 0.0).expect("rejected");
    assert_eq!((shown.percent, shown.resets_at), (Some(100.0), Some(100.0)));
}

#[test]
fn alternatives_put_the_most_room_first_and_drop_full_or_signed_out_accounts() {
    let snapshot = json!({ "accounts": [
        { "id": "a", "name": "Current", "signedIn": true },
        { "id": "b", "name": "Busy", "signedIn": true },
        { "id": "c", "name": "Calm", "signedIn": true },
        { "id": "d", "name": "Full", "signedIn": true },
        { "id": "e", "name": "Out", "signedIn": false },
    ] });
    let usage = |id: &str| {
        let p = match id {
            "b" => 70,
            "c" => 10,
            "d" => 100,
            _ => 0,
        };
        Some(json!({ "status": "ok", "windows": [{ "kind": "five_hour", "percent": p }] }))
    };
    let names: Vec<String> = alternatives(Provider::Claude, &snapshot, &usage, "a", 0.0).into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["Calm", "Busy"]);
    let ag: Vec<String> = alternatives(Provider::Antigravity, &snapshot, &usage, "a", 0.0).into_iter().map(|c| c.name).collect();
    assert_eq!(ag, ["Busy", "Calm", "Full"], "Antigravity keeps its order and reads no usage");
}

#[test]
fn the_dock_words_match_react() {
    let l = limit(json!({ "status": "allowed_warning", "percent": 83.6, "kind": "five_hour" }));
    assert_eq!(warning_title(Provider::Claude, "Work", &l), "Work has used 84% of its 5-hour limit.");
    assert_eq!(notice_title(Provider::Codex, "Work", &l), "Work reached its 5-hour limit.");
    let best = Choice { id: "b".into(), name: "Home".into(), percent: Some(12.4) };
    assert_eq!(notice_body(Provider::Claude, Some("resets in 2h"), Some(&best)), "Resets in 2h. Your draft is kept.");
    assert_eq!(notice_body(Provider::Codex, None, Some(&best)), "It resets soon. Switch to Home (12% used) and continue?");
    assert_eq!(notice_body(Provider::Antigravity, None, None), "The reset time is unknown. No other account has room left right now.");
    assert!(switch_notice(Provider::Codex, "Work", "Home", "5-hour").starts_with("You moved this chat from Codex account Work to Home because Work reached its 5-hour limit."));
}

#[test]
fn a_newer_turn_replaces_a_scheduled_continue() {
    assert!(!turn_replaced(Some("t1"), Some("t1")));
    assert!(!turn_replaced(Some("t1"), None));
    assert!(turn_replaced(Some("t1"), Some("t2")));
    assert!(turn_replaced(None, Some("t2")));
}

#[test]
fn host_limit_actions_read() {
    let switched = json!({ "action": "switched", "from": { "id": "a", "name": "Work" }, "to": { "id": "b", "name": "Home" }, "fromAgentId": "ag-1", "newAgentId": "ag-2" });
    assert_eq!(
        LimitAction::from_value(&switched),
        Some(LimitAction::Switched { from_agent: Some("ag-1".into()), new_agent: "ag-2".into(), from_name: "Work".into(), to_name: "Home".into() })
    );
    assert_eq!(LimitAction::from_value(&json!({ "action": "resume_scheduled", "at": 5.0 })), Some(LimitAction::ResumeScheduled(5.0)));
    assert_eq!(LimitAction::from_value(&json!({ "action": "other" })), None);
}

#[test]
fn a_codex_rejection_takes_a_reset_only_from_its_own_window() {
    let usage = json!({ "status": "ok", "windows": [
        { "kind": "weekly", "percent": 90, "resetsAt": "2099-01-01T00:00:00Z" },
        { "kind": "session", "percent": 50 },
    ] });
    let five = json!({ "status": "rejected", "kind": "five_hour" });
    assert_eq!(display_limit(Provider::Codex, Some(&five), Some(&usage), 0.0).expect("rejected").resets_at, None, "the weekly reset is not the 5-hour one");
    let weekly = json!({ "status": "rejected", "kind": "seven_day" });
    assert_eq!(display_limit(Provider::Codex, Some(&weekly), Some(&usage), 0.0).expect("rejected").resets_at, Some(4_070_908_800.0));
}

#[test]
fn a_dismissed_warning_for_one_window_does_not_hide_another() {
    let session = limit(json!({ "status": "allowed_warning", "kind": "five_hour" }));
    let weekly = limit(json!({ "status": "allowed_warning", "kind": "seven_day" }));
    assert_ne!(dismiss_key("c", &session), dismiss_key("c", &weekly));
}

#[test]
fn a_warning_without_a_share_names_none() {
    let near = limit(json!({ "status": "allowed_warning", "kind": "seven_day" }));
    assert_eq!(warning_title(Provider::Claude, "Work", &near), "Work is close to its weekly limit.");
}

#[test]
fn a_limit_is_shown_until_its_window_resets() {
    let live = json!({ "status": "rejected", "kind": "five_hour", "resetsAt": 100.0 });
    for provider in [Provider::Claude, Provider::Codex, Provider::Antigravity] {
        assert!(display_limit(provider, Some(&live), None, 99_999.0).is_some());
        assert_eq!(display_limit(provider, Some(&live), None, 100_000.0), None);
    }
}

#[test]
fn a_monthly_codex_window_warns_by_its_name() {
    let usage = json!({ "status": "ok", "windows": [{ "kind": "monthly", "percent": 90, "resetsAt": null }] });
    let shown = display_limit(Provider::Codex, None, Some(&usage), 0.0).expect("a warning");
    assert_eq!(warning_title(Provider::Codex, "Work", &shown), "Work has used 90% of its monthly limit.");
}

#[test]
fn antigravity_skips_accounts_the_host_saw_reach_a_limit() {
    let snapshot = json!({ "accounts": [
        { "id": "a", "name": "Current", "signedIn": true, "limitedUntil": 9_000 },
        { "id": "b", "name": "Limited", "signedIn": true, "limitedUntil": 5_000 },
        { "id": "c", "name": "Free", "signedIn": true },
    ] });
    let names = |p, now| alternatives(p, &snapshot, &|_| None, "a", now).into_iter().map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names(Provider::Antigravity, 4_999.0), ["Free"]);
    assert_eq!(names(Provider::Antigravity, 5_000.0), ["Limited", "Free"], "the Account is back once its limit ends");
    assert_eq!(names(Provider::Codex, 4_999.0), ["Limited", "Free"]);
    assert_eq!(next_room(&snapshot, 4_999.0), Some(5_000.0));
    assert_eq!(next_room(&snapshot, 9_000.0), None);
}

#[test]
fn a_lone_antigravity_account_says_nothing_of_others() {
    let lone = json!({ "accounts": [{ "id": "a" }] });
    assert!(!has_other_accounts(&lone, "a"));
    assert!(has_other_accounts(&json!({ "accounts": [{ "id": "a" }, { "id": "b" }] }), "a"));
    assert_eq!(lone_notice_body(Provider::Antigravity, None), "The reset time is unknown.");
    assert_eq!(lone_notice_body(Provider::Antigravity, Some("resets in 2h")), "Resets in 2h.");
    assert_eq!(lone_notice_body(Provider::Codex, None), "It resets soon. No other account has room left right now.");
}

#[test]
fn only_an_antigravity_plan_limit_error_is_one() {
    assert!(is_antigravity_limit_error(Some(&json!({ "agent": "antigravity", "errorKind": "quota_exhausted", "resetsAt": null }))));
    assert!(!is_antigravity_limit_error(Some(&json!({ "errorKind": "quota_exhausted" }))));
    assert!(!is_antigravity_limit_error(Some(&json!({ "agent": "antigravity", "errorKind": "other" }))));
    assert!(!is_antigravity_limit_error(None));
}
