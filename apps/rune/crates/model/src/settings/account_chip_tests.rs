//! The account chips' words, against `lib/*-usage-format.ts`, the chips and `chatSwitchToast`.

use serde_json::json;

use super::*;

fn snapshot() -> Value {
    json!({
        "accounts": [
            { "id": "default", "name": "Personal", "builtin": true, "signedIn": true },
            { "id": "work", "name": "Work", "builtin": false, "signedIn": true },
            { "id": "old", "name": "Old", "builtin": false, "signedIn": false }
        ],
        "defaultAccountId": "default",
        "projectAccounts": { "p-a": "work" },
        "chatAccounts": { "chat-own": "default", "chat-gone": "removed" },
        "autoSwitch": false
    })
}

#[test]
fn a_chat_runs_its_own_account_then_its_projects_then_the_default() {
    let s = snapshot();
    assert_eq!(account_for(&s, "p-a", Some("chat-own")).as_deref(), Some("default"));
    assert_eq!(account_for(&s, "p-a", Some("chat-other")).as_deref(), Some("work"));
    assert_eq!(account_for(&s, "p-b", None).as_deref(), Some("default"));
    // An entry naming an Account the host no longer has does not count.
    assert_eq!(own_chat_account(&s, "chat-gone"), None);
    assert_eq!(account_for(&s, "p-a", Some("chat-gone")).as_deref(), Some("work"));
}

#[test]
fn managed_configs_name_their_provider() {
    assert_eq!(provider_for_config("acp-registry:claude-acp"), Some(Provider::Claude));
    assert_eq!(provider_for_config("acp-registry:codex-acp"), Some(Provider::Codex));
    assert_eq!(provider_for_config("acp-registry:antigravity-acp"), Some(Provider::Antigravity));
    assert_eq!(provider_for_config("custom:gemini"), None);
}

#[test]
fn the_claude_chip_shows_the_five_hour_window_and_a_hot_other_one() {
    let usage = json!({ "status": "ok", "subscriptionType": "max", "windows": [
        { "kind": "weekly_all", "group": "weekly", "scope": null, "percent": 85.4 },
        { "kind": "session", "group": "session", "scope": null, "percent": 41.5 }
    ]});
    let account = json!({ "id": "work", "signedIn": true });
    let (readings, signed_out) = chip_readings(Provider::Claude, &account, Some(&usage), None, 0.0);
    assert!(!signed_out);
    let shown: Vec<(String, i64)> = readings.iter().map(|r| (r.short.clone(), r.percent)).collect();
    assert_eq!(shown, [("5h".to_owned(), 42), ("Wk".to_owned(), 85)]);
    assert_eq!(chip_tone(&readings), UsageTone::Warning);
    assert_eq!(
        chip_aria(Provider::Claude, false, "Work", &readings),
        "Claude account: Work, 5-hour 42% used, weekly 85% used. Change account"
    );
    // A calm other window stays off the chip but is in the menu row.
    let calm = json!({ "status": "ok", "subscriptionType": "max", "windows": [
        { "kind": "weekly_all", "group": "weekly", "percent": 10 },
        { "kind": "session", "group": "session", "percent": 5 }
    ]});
    let (readings, _) = chip_readings(Provider::Claude, &account, Some(&calm), None, 0.0);
    assert_eq!(readings.len(), 1);
    assert_eq!(row_detail(Provider::Claude, &account, Some(&calm), 0.0), "Max · 5-hour 5% · Weekly 10%");
}

#[test]
fn a_live_claude_limit_replaces_its_window_until_it_resets() {
    let usage = json!({ "status": "ok", "windows": [{ "kind": "session", "group": "session", "percent": 20 }]});
    let live = json!({ "status": "allowed_warning", "kind": "five_hour", "percent": 91, "resetsAt": 2000 });
    let (main, _) = five_hour_usage(Some(&usage), Some(&live), 1_000_000.0).unwrap();
    assert_eq!(main.percent, 91);
    let (main, _) = five_hour_usage(Some(&usage), Some(&live), 3_000_000.0).unwrap();
    assert_eq!(main.percent, 20, "a reset live limit is ignored");
}

#[test]
fn a_signed_out_account_shows_no_readings_and_says_why() {
    let account = json!({ "id": "old", "signedIn": false });
    let usage = json!({ "status": "ok", "windows": [{ "kind": "session", "percent": 50 }]});
    assert_eq!(chip_readings(Provider::Claude, &account, Some(&usage), None, 0.0), (Vec::new(), true));
    assert_eq!(row_detail(Provider::Claude, &account, None, 0.0), "Signed out · sign in from Manage accounts");
    assert_eq!(row_detail(Provider::Codex, &account, None, 0.0), "Signed out");
}

#[test]
fn the_codex_chip_adds_the_weekly_window_only_when_it_is_not_calm() {
    let account = json!({ "id": "a", "signedIn": true });
    let calm = json!({ "status": "ok", "planType": "plus", "windows": [
        { "kind": "session", "percent": 30 }, { "kind": "weekly", "percent": 50 }
    ]});
    let (readings, _) = chip_readings(Provider::Codex, &account, Some(&calm), None, 0.0);
    assert_eq!(readings.iter().map(|r| r.short.as_str()).collect::<Vec<_>>(), ["5h"]);
    assert_eq!(row_detail(Provider::Codex, &account, Some(&calm), 0.0), "Plus · 5-hour 30% · Weekly 50%");
    let hot = json!({ "status": "ok", "windows": [
        { "kind": "session", "percent": 30 }, { "kind": "weekly", "percent": 95 }
    ]});
    let (readings, _) = chip_readings(Provider::Codex, &account, Some(&hot), None, 0.0);
    assert_eq!(readings.iter().map(|r| r.short.as_str()).collect::<Vec<_>>(), ["5h", "Wk"]);
}

#[test]
fn the_antigravity_rows_name_the_tier_and_the_most_used_open_model() {
    let account = json!({ "id": "g", "signedIn": true });
    let usage = json!({ "status": "ok", "planType": "Google AI Pro", "windows": [
        { "kind": "model", "label": "Gemini 3 Pro", "modelId": "gemini-3-pro", "percent": 40, "resetsAt": "2026-11-29T20:00:00Z" },
        { "kind": "model", "label": "", "modelId": "claude-sonnet", "percent": 90, "resetsAt": "2026-11-29T09:00:00.000Z" },
        { "kind": "model", "label": "Gemini Flash", "modelId": "flash", "percent": 12, "resetsAt": null }
    ]});
    // 2026-11-29T12:00:00Z: the 90% window reset at 09:00 and no longer counts.
    let noon = 1_795_953_600_000.0;
    assert_eq!(chrono_like_parse("2026-11-29T12:00:00Z"), Some(noon));
    assert_eq!(chrono_like_parse("2026-11-29T14:00:00+02:00"), Some(noon));
    let (readings, _) = chip_readings(Provider::Antigravity, &account, Some(&usage), None, noon);
    assert_eq!(readings.len(), 1);
    assert_eq!((readings[0].short.as_str(), readings[0].percent), ("Gemini 3 Pro", 40));
    assert_eq!(
        chip_aria(Provider::Antigravity, true, "Me", &readings),
        "Antigravity account: Me, Gemini 3 Pro 40% used. Change account"
    );
    assert_eq!(row_detail(Provider::Antigravity, &account, Some(&usage), noon), "Google AI Pro · Gemini 3 Pro 40%");
    let unchecked = json!({ "status": "not_checked", "planType": "Google AI Pro", "windows": [] });
    assert_eq!(row_detail(Provider::Antigravity, &account, Some(&unchecked), noon), "Google AI Pro");
    assert_eq!(row_detail(Provider::Antigravity, &account, None, noon), "Signed in");
}

#[test]
fn switch_toasts_say_what_the_choice_did() {
    assert_eq!(chat_switch_toast(ChatSwitch::Unchanged, Some("Work")), None);
    assert_eq!(chat_switch_toast(ChatSwitch::Kept, Some("Work")), Some((ToastLevel::Success, "This chat now uses Work".into(), None)));
    assert_eq!(
        chat_switch_toast(ChatSwitch::Restarted, None),
        Some((ToastLevel::Success, "This chat follows the project again".into(), None))
    );
    assert_eq!(
        chat_switch_toast(ChatSwitch::Pending, None),
        Some((ToastLevel::Info, "This chat moves to the project account when its reply ends".into(), None))
    );
    assert_eq!(
        chat_switch_toast(ChatSwitch::Failed, Some("Work")),
        Some((ToastLevel::Error, "Could not restart this chat on Work".into(), Some("Send a message to continue.".into())))
    );
    assert_eq!(chat_switch_toast(ChatSwitch::Lost, None).map(|t| t.0), Some(ToastLevel::Info));
}

/// #2546: a non-ASCII character in the first 19 bytes is no timestamp, and does not panic
/// (React's `Date.parse` gives `NaN`, read as no reset time).
#[test]
fn a_timestamp_with_a_wide_character_in_its_first_19_bytes_does_not_parse() {
    assert_eq!(chrono_like_parse("2026-é1-29T12:00:00Z"), None);
    assert_eq!(chrono_like_parse("2026-11-29T1🚀:00Z"), None);
    assert_eq!(chrono_like_parse("2026-11-29T12:00:0é"), None);
    assert_eq!(iso_ms(Some("年026-11-29T12:00:00Z")), None);
}

#[test]
fn a_full_monthly_codex_window_shows_beside_the_session() {
    let usage = json!({ "status": "ok", "windows": [
        { "kind": "session", "percent": 20, "resetsAt": null },
        { "kind": "weekly", "percent": 10, "resetsAt": null },
        { "kind": "monthly", "percent": 95, "resetsAt": null }] });
    let (main, other) = codex_chip_usage(Some(&usage)).unwrap();
    assert_eq!((main.short.as_str(), other.unwrap().short.as_str()), ("5h", "Mo"));
}
