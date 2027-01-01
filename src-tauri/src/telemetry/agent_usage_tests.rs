use std::path::Path;
use std::sync::atomic::Ordering;

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};

use super::agent_usage::{self, AgentUsage, FinishedTurn};
use super::catalog::AgentKind;
use super::daily;
use super::model_kind::ModelKind;
use super::policy::{EnvSwitches, OffSwitch};
use super::sender::Queued;
use super::state::{Choice, InstallId};
use super::tests::open_without_off_switch;
use super::{ConsentChange, Telemetry};

fn monday() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 21, 9, 0, 0).unwrap()
}

fn tuesday() -> DateTime<Utc> {
    monday() + Duration::days(1)
}

fn set_usage(telemetry: &Telemetry, usage: Choice) {
    telemetry
        .update(&ConsentChange {
            usage: Some(usage),
            noticed: Some(true),
            ..ConsentChange::default()
        })
        .unwrap();
}

fn consented(dir: &Path) -> Telemetry {
    let telemetry = open_without_off_switch(dir);
    set_usage(&telemetry, Choice::Granted);
    telemetry
}

fn usage(total: u64, input: u64, output: u64) -> Value {
    json!({ "totalTokens": total, "inputTokens": input, "outputTokens": output })
}

fn response(usage: Option<Value>) -> Value {
    match usage {
        Some(usage) => json!({ "stopReason": "end_turn", "usage": usage }),
        None => json!({ "stopReason": "end_turn" }),
    }
}

fn claude_turn(usage: Option<Value>) -> FinishedTurn {
    FinishedTurn::new(
        AgentKind::ClaudeAcp,
        ModelKind::of_model_id("claude-opus-5-5"),
        &response(usage),
    )
}

/// What [`super::agent_turn`] does, with a fixed clock.
fn finish(telemetry: &Telemetry, turn: FinishedTurn, at: DateTime<Utc>) {
    if telemetry.count_agent_turn(turn, at) {
        telemetry.save_daily_totals();
    }
}

fn stored_days(dir: &Path) -> usize {
    daily::load::<AgentUsage>(dir).days.len()
}

fn take_queue(telemetry: &Telemetry) -> Vec<Queued> {
    std::mem::take(&mut telemetry.pending.lock().queue)
}

fn queued_usage(telemetry: &Telemetry) -> Vec<Value> {
    take_queue(telemetry)
        .iter()
        .map(|queued| Value::Object(queued.event.properties()))
        .collect()
}

#[test]
fn a_day_of_turns_becomes_one_event_per_agent_and_model() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let codex = |model: &str, usage| {
        FinishedTurn::new(
            AgentKind::CodexAcp,
            ModelKind::of_model_id(model),
            &response(usage),
        )
    };
    let full = json!({
        "totalTokens": 1_290, "inputTokens": 100, "outputTokens": 40,
        "cachedReadTokens": 1_000, "cachedWriteTokens": 150, "thoughtTokens": 7,
    });
    for turn in [
        claude_turn(Some(full)),
        claude_turn(Some(usage(3, 1, 2))),
        claude_turn(None),
        codex("gpt-6.1-sol", None),
        codex("acme/secret-finetune", Some(usage(30, 10, 20))),
    ] {
        finish(&telemetry, turn, monday());
    }

    telemetry.queue_daily_totals(monday() + Duration::hours(14));
    assert_eq!(
        queued_usage(&telemetry),
        Vec::<Value>::new(),
        "still Monday"
    );

    telemetry.queue_daily_totals(tuesday());
    assert_eq!(
        queued_usage(&telemetry),
        vec![
            json!({
                "agent": "claude-acp", "model": "claude-opus-5-5", "turns": 3,
                "tokens_reported": true, "input_tokens": 101, "output_tokens": 42,
                "cache_tokens": 1_150, "thought_tokens": 7,
            }),
            json!({
                "agent": "codex-acp", "model": "gpt-6-1-sol", "turns": 1,
                "tokens_reported": false,
            }),
            json!({
                "agent": "codex-acp", "model": "custom", "turns": 1,
                "tokens_reported": true, "input_tokens": 10, "output_tokens": 20,
                "cache_tokens": 0,
            }),
        ]
    );
}

fn day_of(agent: AgentKind, selected: &str, response: Value) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let turn = FinishedTurn::new(agent, ModelKind::of_model_id(selected), &response);
    finish(&telemetry, turn, monday());
    telemetry.queue_daily_totals(tuesday());
    queued_usage(&telemetry)
}

/// The quota block is what the Claude adapter's own `quotaMeta` returns for a
/// main loop on Opus whose sub-agent on Haiku spent more.
#[test]
fn a_claude_turn_counts_under_its_main_model_and_splits_the_tokens() {
    let day = day_of(
        AgentKind::ClaudeAcp,
        "default",
        json!({
            "stopReason": "end_turn",
            "usage": {
                "inputTokens": 5, "outputTokens": 30, "cachedReadTokens": 400,
                "cachedWriteTokens": 7, "totalTokens": 442,
            },
            "_meta": { "quota": {
                "token_count": {
                    "totalTokens": 442, "inputTokens": 5, "cachedInputTokens": 400,
                    "cachedWriteTokens": 7, "outputTokens": 30, "reasoningOutputTokens": 0,
                },
                "model_usage": [
                    { "model": "claude-opus-5-6[1m]", "token_count": {
                        "totalTokens": 442, "inputTokens": 5, "cachedInputTokens": 400,
                        "cachedWriteTokens": 7, "outputTokens": 30, "reasoningOutputTokens": 0,
                    } },
                    { "model": "claude-haiku-5-5", "token_count": {
                        "totalTokens": 6_200, "inputTokens": 900, "cachedInputTokens": 5_000,
                        "cachedWriteTokens": 100, "outputTokens": 200, "reasoningOutputTokens": 0,
                    } },
                ],
            } },
        }),
    );
    assert_eq!(
        day,
        vec![
            json!({
                "agent": "claude-acp", "model": "claude-opus-5-6", "turns": 1,
                "tokens_reported": true, "input_tokens": 5, "output_tokens": 30,
                "cache_tokens": 407,
            }),
            json!({
                "agent": "claude-acp", "model": "claude-haiku-5-5", "turns": 0,
                "tokens_reported": true, "input_tokens": 900, "output_tokens": 200,
                "cache_tokens": 5_100,
            }),
        ]
    );
}

#[test]
fn a_codex_turn_counts_under_the_model_its_answer_names() {
    let tokens = json!({
        "totalTokens": 1_500, "inputTokens": 200, "cachedInputTokens": 1_000,
        "cacheWriteInputTokens": 50, "outputTokens": 250, "reasoningOutputTokens": 90,
    });
    let day = day_of(
        AgentKind::CodexAcp,
        "gpt-6-sol",
        json!({
            "stopReason": "end_turn",
            "usage": {
                "totalTokens": 1_500, "inputTokens": 200, "cachedReadTokens": 1_000,
                "cachedWriteTokens": 50, "outputTokens": 250, "thoughtTokens": 90,
            },
            "_meta": { "quota": {
                "token_count": tokens,
                "model_usage": [{ "model": "gpt-6.1-sol", "token_count": tokens }],
            } },
        }),
    );
    assert_eq!(
        day,
        vec![json!({
            "agent": "codex-acp", "model": "gpt-6-1-sol", "turns": 1,
            "tokens_reported": true, "input_tokens": 200, "output_tokens": 250,
            "cache_tokens": 1_050, "thought_tokens": 90,
        })]
    );
}

#[test]
fn a_model_name_the_list_does_not_hold_leaves_as_custom() {
    let row = |model: &str, output: u32| json!({ "model": model, "token_count": { "outputTokens": output } });
    let day = day_of(
        AgentKind::ClaudeAcp,
        "opus",
        json!({
            "stopReason": "end_turn",
            "_meta": { "quota": { "model_usage": [
                row("acme/secret-finetune", 40), row("claude-haiku-5-5", 10), row("acme/other", 2),
            ] } },
        }),
    );
    assert_eq!(
        day,
        vec![
            json!({
                "agent": "claude-acp", "model": "custom", "turns": 1, "tokens_reported": true,
                "input_tokens": 0, "output_tokens": 42, "cache_tokens": 0,
            }),
            json!({
                "agent": "claude-acp", "model": "claude-haiku-5-5", "turns": 0,
                "tokens_reported": true, "input_tokens": 0, "output_tokens": 10,
                "cache_tokens": 0,
            }),
        ]
    );
}

#[test]
fn a_model_list_that_cannot_be_read_leaves_the_turn_with_the_selected_model() {
    for rows in [
        json!([]),
        json!("none"),
        json!([{ "model": "claude-opus-5-6" }]),
    ] {
        let day = day_of(
            AgentKind::ClaudeAcp,
            "opus",
            json!({
                "stopReason": "end_turn",
                "usage": { "totalTokens": 3, "inputTokens": 1, "outputTokens": 2 },
                "_meta": { "quota": { "model_usage": rows } },
            }),
        );
        assert_eq!(
            day,
            vec![json!({
                "agent": "claude-acp", "model": "opus", "turns": 1, "tokens_reported": true,
                "input_tokens": 1, "output_tokens": 2, "cache_tokens": 0,
            })]
        );
    }
}

#[test]
fn a_day_that_ended_while_the_host_was_off_is_sent_once_under_its_own_date() {
    let dir = tempfile::tempdir().unwrap();
    let now = Utc::now();
    let worked = now - Duration::days(3);
    finish(&consented(dir.path()), claude_turn(None), worked);

    let restarted = open_without_off_switch(dir.path());
    restarted.queue_daily_totals(now);
    restarted.queue_daily_totals(now);
    let batch = take_queue(&restarted);
    assert_eq!(batch.len(), 1, "a day already queued is not queued twice");
    assert_eq!(
        batch[0].to_wire()["timestamp"],
        worked.format("%Y-%m-%dT12:00:00.000Z").to_string()
    );
    assert_eq!(batch[0].event.properties()["turns"], 1);

    restarted.mark_sent(&batch);
    restarted.queue_daily_totals(now);
    assert!(take_queue(&restarted).is_empty());
    let again = open_without_off_switch(dir.path());
    again.queue_daily_totals(now);
    assert!(take_queue(&again).is_empty(), "the sent day left the disk");
}

#[test]
fn a_send_repeated_after_a_crash_keeps_its_event_id() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    finish(&telemetry, claude_turn(None), monday());
    telemetry.queue_daily_totals(tuesday());
    let first = take_queue(&telemetry);

    let after_crash = open_without_off_switch(dir.path());
    after_crash.queue_daily_totals(tuesday());
    assert_eq!(take_queue(&after_crash), first);

    finish(&after_crash, claude_turn(None), tuesday());
    after_crash.forget_sent_totals(&first, tuesday());
    after_crash.queue_daily_totals(tuesday() + Duration::days(1));
    let next_day = take_queue(&after_crash);
    assert_eq!(next_day.len(), 1);
    assert_ne!(next_day[0].uuid, first[0].uuid, "another day, another id");
}

#[test]
fn a_forced_flush_sends_the_running_day_and_keeps_counting_it() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    finish(&telemetry, claude_turn(None), monday());
    telemetry.daily_totals_forced.store(true, Ordering::Relaxed);
    telemetry.queue_daily_totals(monday());
    let forced = take_queue(&telemetry);
    assert_eq!(forced[0].event.properties()["turns"], 1);
    telemetry.forget_sent_totals(&forced, monday());

    finish(&telemetry, claude_turn(None), monday());
    telemetry.queue_daily_totals(tuesday());
    let closed = take_queue(&telemetry);
    assert_eq!(closed[0].event.properties()["turns"], 2);
    assert_eq!(closed[0].uuid, forced[0].uuid);
    telemetry.forget_sent_totals(&forced, tuesday());
    assert_eq!(
        stored_days(dir.path()),
        1,
        "the smaller total that was sent does not close the day"
    );
}

#[test]
fn nothing_is_counted_before_the_notice_or_after_an_opt_out() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = open_without_off_switch(dir.path());
    finish(&telemetry, claude_turn(None), monday());
    assert!(!dir.path().join(agent_usage::FILE).exists());

    set_usage(&telemetry, Choice::Granted);
    let now = Utc::now();
    finish(&telemetry, claude_turn(None), now);
    assert!(dir.path().join(agent_usage::FILE).exists());

    set_usage(&telemetry, Choice::Denied);
    assert!(
        !dir.path().join(agent_usage::FILE).exists(),
        "opting out deletes the stored totals"
    );
    finish(&telemetry, claude_turn(None), now);
    set_usage(&telemetry, Choice::Granted);
    take_queue(&telemetry);
    telemetry.queue_daily_totals(now + Duration::days(1));
    assert!(take_queue(&telemetry).is_empty());
}

#[test]
fn an_off_switch_at_the_next_start_clears_the_stored_totals() {
    let dir = tempfile::tempdir().unwrap();
    finish(&consented(dir.path()), claude_turn(None), monday());
    let restarted = open_without_off_switch(dir.path());
    *restarted.env.lock() = EnvSwitches {
        off: Some(OffSwitch::DoNotTrack),
    };
    restarted.queue_daily_totals(tuesday());
    assert!(take_queue(&restarted).is_empty());
    assert!(!dir.path().join(agent_usage::FILE).exists());
}

#[test]
fn totals_of_an_earlier_install_id_never_leave_under_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    finish(&telemetry, claude_turn(None), monday());
    telemetry.queue_daily_totals(tuesday());
    let old = take_queue(&telemetry);

    telemetry.state.lock().install_id = InstallId::mint();
    telemetry.queue_daily_totals(tuesday());
    assert!(take_queue(&telemetry).is_empty());
    assert!(!dir.path().join(agent_usage::FILE).exists());

    finish(&telemetry, claude_turn(None), monday());
    telemetry.queue_daily_totals(tuesday());
    let new = take_queue(&telemetry);
    assert_eq!(new.len(), 1);
    assert_ne!(new[0].distinct_id, old[0].distinct_id);
    assert_ne!(new[0].uuid, old[0].uuid, "the event id follows the install");
}

#[test]
fn a_day_the_ingest_would_refuse_as_too_old_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    finish(&telemetry, claude_turn(None), monday());
    finish(&telemetry, claude_turn(None), tuesday());
    telemetry.queue_daily_totals(monday() + Duration::days(29));
    let batch = take_queue(&telemetry);
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].to_wire()["timestamp"], "2026-12-22T12:00:00.000Z");
}

#[test]
fn a_finished_day_waits_for_the_same_random_delay_as_the_ping() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    telemetry.queue_daily_ping(monday());
    finish(&telemetry, claude_turn(None), monday());
    take_queue(&telemetry);

    let midnight = Utc.with_ymd_and_hms(2026, 12, 22, 0, 0, 0).unwrap();
    telemetry.queue_daily_ping(midnight);
    telemetry.queue_daily_totals(midnight);
    assert!(take_queue(&telemetry).is_empty());
    telemetry.queue_daily_totals(midnight + Duration::minutes(61));
    assert_eq!(take_queue(&telemetry).len(), 1);
}

#[test]
fn an_absurd_token_count_stays_an_integer_the_ingest_accepts() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    for _ in 0..2 {
        let turn = claude_turn(Some(usage(u64::MAX, u64::MAX, 1)));
        finish(&telemetry, turn, monday());
    }
    telemetry.queue_daily_totals(tuesday());
    let props = &queued_usage(&telemetry)[0];
    assert_eq!(props["input_tokens"], 9_007_199_254_740_991_u64);
    assert_eq!(props["output_tokens"], 2);
}

#[test]
fn totals_that_could_not_be_saved_are_saved_at_the_next_pass() {
    let dir = tempfile::tempdir().unwrap();
    let telemetry = consented(dir.path());
    let blocker = dir.path().join(format!("{}.tmp", agent_usage::FILE));
    std::fs::create_dir(&blocker).unwrap();
    finish(&telemetry, claude_turn(None), monday());
    assert!(!dir.path().join(agent_usage::FILE).exists());

    std::fs::remove_dir(&blocker).unwrap();
    telemetry.queue_daily_totals(monday());
    assert_eq!(stored_days(dir.path()), 1);
}

#[test]
fn a_damaged_file_starts_the_totals_again() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(agent_usage::FILE), b"{\"days\":[{").unwrap();
    let telemetry = consented(dir.path());
    finish(&telemetry, claude_turn(None), monday());
    assert_eq!(stored_days(dir.path()), 1);
}
