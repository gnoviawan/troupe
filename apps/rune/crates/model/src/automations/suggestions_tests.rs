use serde_json::json;

use super::*;

fn one(fingerprint: &str) -> serde_json::Value {
    json!({
        "fingerprint": fingerprint,
        "representative": "summarize PRs",
        "occurrences": 3,
        "days": 3,
        "last_at": 1,
        "cadence": { "schedule": {}, "label": "weekdays at 09:00" }
    })
}

#[test]
fn a_list_reads_each_suggestion() {
    let list = parse_list(&json!([one("fp1"), one("fp2")])).expect("list");
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].fingerprint, "fp2");
    assert_eq!(list[0].cadence_label, "weekdays at 09:00");
    assert_eq!(parse_list(&json!([])).expect("empty"), Vec::new());
}

#[test]
fn a_reply_of_another_shape_fails_whole() {
    assert!(parse_list(&json!(null)).is_err());
    assert!(parse_list(&json!({ "suggestions": [] })).is_err());
    let err = parse_list(&json!([one("fp1"), null])).expect_err("null element");
    assert!(err.starts_with("suggestions[1]"), "{err}");
    let mut broken = one("fp3");
    broken["days"] = json!("three");
    assert!(parse_list(&json!([broken])).is_err());
}

#[test]
fn a_snoozed_suggestion_of_this_project_is_not_offered() {
    let list = parse_list(&json!([one("fp1"), one("fp2")])).expect("list");
    let mut snoozes = Snoozes::default();
    snoozes.snooze("p-a", "fp1", 1_000.0);
    let shown: Vec<_> = open(&list, "p-a", &snoozes, 2_000.0).iter().map(|s| s.fingerprint.as_str()).collect();
    assert_eq!(shown, ["fp2"]);
    // Another project's snooze does not hide it, and the day's end brings it back.
    assert_eq!(open(&list, "p-b", &snoozes, 2_000.0).len(), 2);
    assert_eq!(open(&list, "p-a", &snoozes, 1_000.0 + crate::automation_suggestion::SNOOZE_MS + 1.0).len(), 2);
}
