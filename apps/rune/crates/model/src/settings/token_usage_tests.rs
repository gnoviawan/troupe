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
    let week = history().range(PERIODS[0]);
    let totals: Vec<f64> = week.bars.iter().map(Tokens::total).collect();
    assert_eq!(totals, [0.0, 0.0, 0.0, 0.0, 0.0, 70.0, 56.0]);
    assert_eq!(week.total, Tokens { input: 9.0, output: 18.0, cached: 99.0 });
    let names: Vec<&str> = week.models.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["gpt", "sonnet", "opus"], "the most used model first");
    assert_eq!(week.models[0].bars, [0.0, 0.0, 0.0, 0.0, 0.0, 70.0, 0.0], "each model by its own days");
    // Dec 1 is 30 days before Dec 31: in the fifth week back.
    let weeks = history().range(PERIODS[2]);
    let bars: Vec<f64> = weeks.bars.iter().map(Tokens::total).collect();
    assert_eq!(bars, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1400.0, 0.0, 0.0, 0.0, 126.0]);
    assert_eq!(weeks.models[0].name, "opus");
}

#[test]
fn a_range_is_a_whole_number_of_bars() {
    for p in PERIODS {
        assert_eq!(p.days % p.step, 0, "{}", p.label);
    }
}

#[test]
fn a_reply_that_is_no_history_is_refused() {
    assert_eq!(History::from_value(&json!({})), None);
    assert_eq!(History::from_value(&json!({ "until": "soon", "rows": [] })), None);
}
