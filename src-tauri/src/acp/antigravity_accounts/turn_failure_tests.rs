use super::super::{antigravity_quota_message_at, antigravity_turn_failure_at};
use super::*;

const NOW: i64 = 1_798_860_000_000;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

// The hosts are placeholders: `parity-checklist.test.ts` keeps Google API hosts out of this code.
const EXECUTOR_QUOTA: &str = "\n⚠ agent executor error: generating and executing: Error 429, \
Message: You have exhausted your capacity on this model. Your quota will reset after 3h19m30s., \
Status: RESOURCE_EXHAUSTED, Details: [map[@type:type.example.com/google.rpc.ErrorInfo \
domain:api.example.com metadata:map[model:gemini quotaResetDelay:3h19m30s \
quotaResetTimeStamp:2027-01-02T07:00:00Z] reason:QUOTA_EXHAUSTED] \
map[@type:type.example.com/google.rpc.RetryInfo retryDelay:11970s]]\n";

fn read(text: &str) -> Option<AntigravityTurnFailure> {
    antigravity_turn_failure_at(text, NOW)
}

fn reset(text: &str) -> Option<i64> {
    antigravity_quota_message_at(text, NOW)
        .unwrap_or_else(|| panic!("not a quota message: {text}"))
        .reset_at
}

fn at(rfc3339: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .unwrap()
        .timestamp_millis()
}

#[test]
fn the_observed_quota_chunks_are_read() {
    assert_eq!(
        reset("\n⚠ You have exhausted your quota on this model.\n"),
        None
    );
    assert_eq!(reset(EXECUTOR_QUOTA), Some(at("2027-01-02T07:00:00Z")));
    assert_eq!(
        reset(
            "\n⚠ RESOURCE_EXHAUSTED (code 429): Individual quota reached. Please upgrade your \
             subscription to increase your limits. Resets in 2h30m15s.\n"
        ),
        Some(NOW + 2 * HOUR + 30 * MINUTE + 15_000)
    );
}

#[test]
fn the_reset_falls_back_from_the_timestamp_to_the_delays() {
    let no_stamp = EXECUTOR_QUOTA.replace("2027-01-02T07:00:00Z", "soon");
    assert_eq!(reset(&no_stamp), Some(NOW + 11_970_000));
    let only_text = no_stamp.replace("quotaResetDelay:3h19m30s", "");
    assert_eq!(reset(&only_text), Some(NOW + 11_970_000));
    let only_retry = only_text.replace("Your quota will reset after 3h19m30s.", "");
    assert_eq!(reset(&only_retry), Some(NOW + 11_970_000));
    assert_eq!(reset(&only_retry.replace("retryDelay:11970s", "")), None);
}

#[test]
fn json_details_are_read() {
    let text = r#"⚠ agent executor error: {"error": {"code": 429, "status": "RESOURCE_EXHAUSTED",
"details": [{"reason": "QUOTA_EXHAUSTED", "metadata": {"quotaResetDelay": "90.5s"}}]}}"#;
    assert_eq!(reset(text), Some(NOW + 90_500));
}

#[test]
fn the_reached_limit_messages_are_read() {
    let cases = [
        ("You've reached your quota limit.", None),
        ("You've reached your weekly quota limit.", None),
        (
            "You've reached your quota limit. Resets in 2h30m.",
            Some(NOW + 150 * MINUTE),
        ),
        (
            "You've reached your 5-hour quota limit. Resets in 3d 3h 59m.",
            Some(NOW + 75 * HOUR + 59 * MINUTE),
        ),
        (
            "You've reached your quota limit. Resets in 2 hours, 30 minutes.",
            Some(NOW + 150 * MINUTE),
        ),
        (
            "You've reached your quota limit. Resets on Jan 5, 2027 14:30 UTC.",
            Some(at("2027-01-05T14:30:00Z")),
        ),
        ("You've reached your quota limit. Resets tomorrow.", None),
        ("Your AI credits balance is too low to continue.", None),
    ];
    for (text, expected) in cases {
        assert_eq!(reset(&format!("\n⚠ {text}\n")), expected, "{text}");
    }
}

#[test]
fn durations_are_read_whole() {
    assert_eq!(leading_duration("4m42s."), Some((282_000, ".")));
    assert_eq!(leading_duration("1500ms"), Some((1_500, "")));
    assert_eq!(leading_duration("1h0m0s, Status"), Some((HOUR, ", Status")));
    assert_eq!(leading_duration("3 fortnights"), None);
    assert_eq!(leading_duration("3 months"), None);
    assert_eq!(leading_duration("-5m"), None);
    assert_eq!(leading_duration("99999999h"), None);
}

#[test]
fn an_expired_login_needs_a_sign_in() {
    assert_eq!(
        read("\n⚠ Authentication expired. Please log back in.\n"),
        Some(AntigravityTurnFailure::AuthRequired)
    );
    assert_eq!(
        read("\n⚠ UNAUTHENTICATED (code 401): Request had invalid authentication credentials.\n"),
        Some(AntigravityTurnFailure::AuthRequired)
    );
}

#[test]
fn other_known_failures_are_turn_errors() {
    let cases = [
        (
            "\n⚠ Agent execution terminated due to error.\n",
            "Agent execution terminated due to error.",
        ),
        (
            "\n⚠ agent executor error: generating and executing: Error 400, Message: bad thing, \
             Status: INVALID_ARGUMENT, Details: []\n",
            "agent executor error: generating and executing: Error 400, Message: bad thing, \
             Status: INVALID_ARGUMENT",
        ),
        (
            "⚠ agent executor error: write: disk quota exceeded",
            "agent executor error: write: disk quota exceeded",
        ),
        (
            "\n⚠ INVALID_ARGUMENT (code 400): bad thing\n",
            "INVALID_ARGUMENT (code 400): bad thing",
        ),
        (
            "⚠ agent executor error: Error 429, Message: busy, Status: RESOURCE_EXHAUSTED, \
             Details: [map[reason:MODEL_CAPACITY_EXHAUSTED]]",
            "agent executor error: Error 429, Message: busy, Status: RESOURCE_EXHAUSTED",
        ),
    ];
    for (text, shown) in cases {
        assert_eq!(
            read(text),
            Some(AntigravityTurnFailure::Failed(shown.to_string())),
            "{text}"
        );
    }
}

#[test]
fn ordinary_text_is_not_a_failure() {
    for text in [
        "⚠ This deletes every file in the folder.",
        "⚠ Check your quota before you start.",
        "You have exhausted your quota on this model.",
        "Authentication expired. Please log back in.",
        "⚠ You have exhausted your quota on this model. That is what the log said.",
        "⚠ You've reached your quota limit. Here is how to handle that error.",
        "⚠ agent executor errors happen often",
        "The log says: ⚠ Agent execution terminated due to error.",
        "⚠",
    ] {
        assert_eq!(read(text), None, "{text}");
    }
}
