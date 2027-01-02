use serde_json::json;

use super::*;

#[test]
fn usage_words_match_the_web_client() {
    assert_eq!(usage_tone(79.9), UsageTone::Normal);
    assert_eq!(usage_tone(80.0), UsageTone::Warning);
    assert_eq!(usage_tone(100.0), UsageTone::Critical);
    assert_eq!(claude_window_label("session", None), "5-hour");
    assert_eq!(claude_window_label("weekly_scoped", Some("Opus")), "Weekly · Opus");
    assert_eq!(claude_window_label("extra_usage", None), "Extra usage");
    let now = 1_000_000_000.0;
    assert_eq!(format_reset(Some(now + 20_000.0), now).as_deref(), Some("resets now"));
    assert_eq!(format_reset(Some(now + 45.0 * 60_000.0), now).as_deref(), Some("resets in 45m"));
    assert_eq!(format_reset(Some(now + 134.0 * 60_000.0), now).as_deref(), Some("resets in 2h 14m"));
    assert_eq!(format_reset(Some(now + 120.0 * 60_000.0), now).as_deref(), Some("resets in 2h"));
    assert_eq!(format_reset(Some(now + 70.0 * 3_600_000.0), now).as_deref(), Some("resets in 3d"));
    assert_eq!(format_reset(None, now), None);
    assert_eq!(format_checked(now - 30_000.0, now), "Updated just now");
    assert_eq!(format_checked(now - 4.0 * 60_000.0, now), "Updated 4m ago");
    assert_eq!(format_checked(now - 130.0 * 60_000.0, now), "Updated 2h ago");
    assert_eq!(plan_label(Some("max")).as_deref(), Some("Max"));
    assert_eq!(count_text(1), "1 account");
    assert_eq!(count_text(3), "3 accounts");
}

#[test]
fn a_claude_row_says_its_plan_and_its_state() {
    let ready = json!({ "id": "a", "name": "Work", "builtin": false, "signedIn": true });
    let usage = json!({ "accountId": "a", "status": "ok", "subscriptionType": "max", "checkedAt": 1, "message": null, "windows": [
        { "kind": "session", "group": "session", "scope": null, "percent": 42.0, "resetsAt": null, "severity": null },
        { "kind": "weekly_scoped", "group": "weekly", "scope": "Opus", "percent": 85.0, "resetsAt": null, "severity": null }
    ] });
    assert_eq!(claude_status(&ready, Some(&usage), false, 0), (AccountTone::Warning, "Max · near the Weekly · Opus limit".into()));
    assert_eq!(claude_primary(Some(&usage)).unwrap().label, "Weekly · Opus");
    assert_eq!(claude_others(Some(&usage)).iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["5-hour"]);
    assert_eq!(claude_status(&ready, Some(&usage), true, 0), (AccountTone::Waiting, "Max · waiting for browser".into()));
    let out = json!({ "id": "b", "name": "Home", "builtin": false, "signedIn": false });
    assert_eq!(claude_status(&out, None, false, 2), (AccountTone::SignedOut, "signed out".into()));
    let unknown = json!({ "id": "c", "name": "C", "builtin": false, "signedIn": null });
    assert_eq!(claude_status(&unknown, None, false, 0), (AccountTone::Unknown, "Could not check sign-in".into()));
    assert_eq!(claude_status(&ready, None, false, 2), (AccountTone::Ok, "2 projects".into()));
}

#[test]
fn codex_and_antigravity_rows_list_their_windows() {
    let account = json!({ "id": "a", "name": "A", "builtin": true, "signedIn": true });
    let codex = json!({ "status": "ok", "planType": "plus", "windows": [{ "kind": "session", "percent": 10.0, "resetsAt": null, "windowDurationMins": 300 }, { "kind": "weekly", "percent": 50.0, "resetsAt": null, "windowDurationMins": null }] });
    assert_eq!(meters(Provider::Codex, Some(&codex)).iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["5-hour", "Weekly"]);
    assert_eq!(other_status(&account, Some(&codex), &["alpha".into()]), (AccountTone::Ok, "Plus · alpha".into()));
    let agy = json!({ "status": "ok", "planType": null, "windows": [{ "kind": "model", "label": "", "modelId": "gemini-3-pro", "percent": 3.0, "resetsAt": null }] });
    assert_eq!(meters(Provider::Antigravity, Some(&agy))[0].label, "gemini-3-pro");
    assert_eq!(other_status(&json!({ "signedIn": false }), None, &[]), (AccountTone::SignedOut, "Signed out".into()));
}

#[test]
fn remove_and_default_words() {
    assert!(!shows_default_pill(" Default "));
    assert!(shows_default_pill("Work"));
    assert_eq!(moving_text(1, Some("Work")), "1 project moves to the default account (Work)");
    assert_eq!(moving_text(2, None), "2 projects move to the default account");
}

#[test]
fn a_meter_has_the_tone_of_the_percent_it_shows() {
    let usage = json!({ "status": "ok", "windows": [{ "kind": "session", "percent": 79.6, "resetsAt": null }] });
    let row = claude_primary(Some(&usage)).unwrap();
    let (chip, _) = super::super::account_chip::five_hour_usage(Some(&usage), None, 0.0).unwrap();
    assert_eq!((row.percent as i64, usage_tone(row.percent)), (chip.percent, chip.tone));
}

#[test]
fn a_window_whose_reset_passed_starts_again() {
    let mut usage = json!({ "status": "ok", "windows": [
        { "kind": "session", "percent": 100, "resetsAt": "2026-01-01T00:00:00Z" },
        { "kind": "weekly_all", "percent": 40, "resetsAt": "2026-01-05T00:00:00Z" }] });
    let at = next_reset(&usage).unwrap();
    assert!(!settle_windows(&mut usage, at - 1.0));
    assert!(settle_windows(&mut usage, at));
    let shown: Vec<f64> = claude_all(Some(&usage)).iter().map(|m| m.percent).collect();
    assert_eq!(shown, [0.0, 40.0]);
    assert_eq!(next_reset(&usage), Some(at + 4.0 * 86_400_000.0));
}

#[test]
fn pace_compares_use_with_the_time_that_passed() {
    let meter = |percent: f64| Meter { label: String::new(), percent, resets_at: Some("2026-01-01T05:00:00Z".into()), length_mins: Some(300.0) };
    let start = next_reset(&json!({ "windows": [{ "resetsAt": "2026-01-01T00:00:00Z" }] })).unwrap();
    let hours = |h: f64| start + h * 3_600_000.0;
    assert_eq!(meter(0.0).elapsed(hours(2.5)), Some(0.5));
    assert!(meter(56.0).ahead_of_pace(hours(2.5)));
    assert!(!meter(54.0).ahead_of_pace(hours(2.5)));
    assert!(!meter(20.0).ahead_of_pace(hours(0.25)), "too early to say");
    assert!(!Meter { length_mins: None, ..meter(99.0) }.ahead_of_pace(hours(1.0)));
}

#[test]
fn antigravity_meters_read_as_usage() {
    let mut usage = json!({ "status": "ok", "windows": [
        { "kind": "model", "label": "Gemini Models · Weekly Limit Remaining", "modelId": "g", "percent": 9.0, "resetsAt": null },
        { "kind": "model", "label": "Claude and GPT models · Weekly Limit", "modelId": "c", "percent": 20.0, "resetsAt": null },
        { "kind": "model", "label": "", "modelId": "flash", "percent": 30.0, "resetsAt": null },
        { "kind": "model", "label": "Daily remaining", "modelId": "d", "percent": 100.0, "resetsAt": null },
    ] });
    let labels = |usage: &Value| meters(Provider::Antigravity, Some(usage)).into_iter().map(|m| m.label).collect::<Vec<_>>();
    assert_eq!(labels(&usage)[0], "Gemini Models · Weekly Limit");
    prepare_antigravity_usage(&mut usage);
    assert_eq!(usage["windows"][0]["label"], "Gemini Models · Weekly Limit", "every reader of the label loses the word");
    assert_eq!(
        labels(&usage),
        ["Used: Gemini Models · Weekly Limit", "Used: Claude and GPT models · Weekly Limit", "Used: flash", "Daily"],
        "a full meter keeps its plain label for \"limit reached\""
    );
    assert_eq!(meters(Provider::Codex, Some(&usage))[0].label, "5-hour");
}

#[test]
fn only_a_trailing_remaining_word_goes() {
    assert_eq!(without_remaining("Weekly Limit Remaining "), "Weekly Limit");
    assert_eq!(without_remaining("Remaining quota"), "Remaining quota");
    assert_eq!(without_remaining("Unremaining"), "Unremaining");
    assert_eq!(without_remaining(" Remaining"), " Remaining");
    assert_eq!(without_remaining("Modèle · Semaine"), "Modèle · Semaine");
    let mut unchecked = json!({ "status": "not_checked", "windows": [], "checkedAt": 0 });
    prepare_antigravity_usage(&mut unchecked);
    assert_eq!(unchecked, json!({ "status": "not_checked", "windows": [], "checkedAt": 0 }));
}
