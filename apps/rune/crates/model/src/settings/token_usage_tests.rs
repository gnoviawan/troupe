use serde_json::json;

use super::*;

fn history() -> History {
    let row = |day: &str, agent: &str, model: &str, n: u64| json!({ "day": day, "agent": agent, "model": model, "input": n, "cacheRead": 10 * n, "cacheWrite": n, "output": 2 * n });
    History::from_value(&json!({ "since": "2026-10-03", "until": "2026-12-31", "unreadFiles": 1, "checkedAt": 1, "rows": [
        row("2026-12-01", "claude", "opus", 100),
        row("2026-12-30", "codex", "gpt", 5),
        row("2026-12-31", "claude", "opus", 1),
        row("2026-12-31", "claude", "sonnet", 3),
        row("2026-12-31", "later", "x", 9),
    ] }))
    .expect("a history")
}

#[test]
fn a_range_ends_today_and_sums_its_own_days() {
    let week = history().range(7);
    let totals: Vec<f64> = week.days.iter().map(Tokens::total).collect();
    assert_eq!(totals, [0.0, 0.0, 0.0, 0.0, 0.0, 70.0, 56.0]);
    assert_eq!(week.total, Tokens { input: 9.0, output: 18.0, cached: 99.0 });
    let names: Vec<&str> = week.models.iter().map(|m| m.1.as_str()).collect();
    assert_eq!(names, ["gpt", "sonnet", "opus"], "the most used model first");
    let quarter = history().range(90);
    assert_eq!(quarter.days.len(), 90);
    assert_eq!(quarter.models[0].1, "opus");
}

#[test]
fn a_reply_that_is_no_history_is_refused() {
    assert_eq!(History::from_value(&json!({})), None);
    assert_eq!(History::from_value(&json!({ "until": "soon", "rows": [] })), None);
}

#[test]
fn the_clock_of_the_reader_gives_its_offset() {
    let midnight = iso_ms(Some("2026-12-31T00:00:00Z")).unwrap();
    assert_eq!(utc_offset_minutes(midnight), 0);
    // Midnight in Jakarta is 17:00 UTC the day before; in New York it is 05:00 UTC.
    assert_eq!(utc_offset_minutes(midnight - 7.0 * 3_600_000.0), 420);
    assert_eq!(utc_offset_minutes(midnight + 5.0 * 3_600_000.0), -300);
    assert_eq!(utc_offset_minutes(midnight - 14.0 * 3_600_000.0), 840);
}
