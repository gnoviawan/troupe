//! Failures `agy acp` reports as the last `agent_message_chunk` of a turn
//! that then ends normally. Each one starts with `⚠`. Only known forms count:
//! any other text that starts with that sign is the model's own.

use std::sync::LazyLock;

use regex::Regex;

use super::{absolute_reset, relative_reset, sentence, AntigravityQuotaHit};

/// A failure Antigravity reported as turn text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AntigravityTurnFailure {
    Quota(AntigravityQuotaHit),
    /// The login expired: the user must sign in again.
    AuthRequired,
    /// Any other failure, with the agent's own text. Not masked.
    Failed(String),
}

const WARNING_SIGN: char = '\u{26a0}';
const EXECUTOR_ERROR: &str = "agent executor error";

/// Whole messages that say the quota, or the credits after it, is used up.
const QUOTA_MESSAGES: [&str; 4] = [
    "You have exhausted your quota on this model.",
    "Your AI credits balance is too low to continue.",
    "Your organization's prepaid balance is insufficient. Contact your administrator to add funds.",
    "Your organization is out of prepaid AI credits. Contact your administrator to add more credits.",
];

const AUTH_EXPIRED: &str = "Authentication expired. Please log back in.";

/// Whole messages of other failures.
const FAILURE_MESSAGES: [&str; 2] = [
    "Agent execution terminated due to error.",
    "There was a network issue connecting to the server, please try again.",
];

/// Wording of a used-up quota inside an API error, in lowercase.
const QUOTA_WORDING: [&str; 7] = [
    "exhausted your quota",
    "exhausted your capacity on this model",
    "individual quota reached",
    "third-party quota reached",
    "usage limit reached",
    "model quota exhausted",
    "quota will reset after",
];

/// Longest text read for a failure. A Go stack trace can follow the error.
const MAX_READ_BYTES: usize = 16 * 1024;

/// A reset further away than this is not a real one.
const MAX_DELAY_MS: f64 = 366.0 * 86_400_000.0;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("valid Antigravity failure pattern")
}

/// `You've reached your [%s ]quota limit.[ Resets %s.]`
static REACHED_LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^You['’]ve reached your (?:[^.\n]{1,60} )?quota limit\.(?: Resets ([^\n]{1,80}?)\.?)?$",
    )
});

/// `Error 429, Message: …, Status: RESOURCE_EXHAUSTED, Details: […]`.
static API_ERROR: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?s)Error (\d{3}), Message: .*?, Status: ([A-Z_]+|\d{3})"));

/// `RESOURCE_EXHAUSTED (code 429): …`.
static STATUS_ERROR: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b([A-Z][A-Z_]+|\d{3}) \(code (\d{3})\): "));

static GRPC_ERROR: LazyLock<Regex> = LazyLock::new(|| pattern(r"rpc error: code = ([A-Za-z]+)"));

static JSON_CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r#""code"\s*:\s*(\d{3})\b"#));
static JSON_STATUS: LazyLock<Regex> = LazyLock::new(|| pattern(r#""status"\s*:\s*"([A-Z_]+)""#));

/// Details come as a Go map (`reason:X`) or as JSON (`"reason": "X"`).
static REASON: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"\breason"?\s*:\s*"?([A-Z][A-Z_]+)\b"#));

static RESET_TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"\bquotaResetTimeStamp"?\s*:\s*"?([^\s\]",}]+)"#));
static RESET_DELAY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"\bquotaResetDelay"?\s*:\s*"?([^\s\]",}]+)"#));
/// `google.rpc.RetryInfo`, which plain rate limits carry.
static RETRY_DELAY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"\bretryDelay"?\s*:\s*"?([^\s\]",}]+)"#));

static RESET_IN_TEXT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)\b(?:resets?|refresh(?:es)?) (?:in|after) "));

static DURATION_PART: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)^(\d+(?:\.\d+)?) ?(nanoseconds?|microseconds?|milliseconds?|seconds?|secs?|minutes?|mins?|hours?|hrs?|days?|weeks?|ns|us|µs|μs|ms|w|d|h|m|s)",
    )
});

/// The failure in one `agy acp` chunk, or `None` for other text.
pub(super) fn cli_failure_at(text: &str, now_ms: i64) -> Option<AntigravityTurnFailure> {
    let body = text.trim().strip_prefix(WARNING_SIGN)?;
    let body = body.trim_start_matches('\u{fe0f}').trim();
    if body == AUTH_EXPIRED {
        return Some(AntigravityTurnFailure::AuthRequired);
    }
    if QUOTA_MESSAGES.contains(&body) {
        return Some(quota(None));
    }
    if FAILURE_MESSAGES.contains(&body) {
        return Some(AntigravityTurnFailure::Failed(body.to_string()));
    }
    if let Some(found) = REACHED_LIMIT.captures(body) {
        return Some(quota(
            found
                .get(1)
                .and_then(|when| resets_when(when.as_str(), now_ms)),
        ));
    }
    let body = head(body);
    let executor = body
        .strip_prefix(EXECUTOR_ERROR)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'));
    let status_form = STATUS_ERROR
        .find(body)
        .is_some_and(|found| found.start() == 0);
    (executor || status_form).then(|| api_failure(body, now_ms))
}

fn quota(reset_at: Option<i64>) -> AntigravityTurnFailure {
    AntigravityTurnFailure::Quota(AntigravityQuotaHit { reset_at })
}

fn head(text: &str) -> &str {
    let mut end = text.len().min(MAX_READ_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The HTTP status and the status name of the first API error in `text`.
fn api_status(text: &str) -> (Option<u16>, Option<String>) {
    let code = |digits: &str| digits.parse::<u16>().ok();
    let go = API_ERROR.captures(text).map(|c| {
        (
            c.get(0).map_or(0, |m| m.start()),
            code(&c[1]),
            c[2].to_string(),
        )
    });
    let named = STATUS_ERROR.captures(text).map(|c| {
        (
            c.get(0).map_or(0, |m| m.start()),
            code(&c[2]),
            c[1].to_string(),
        )
    });
    if let Some((_, status, name)) = [go, named].into_iter().flatten().min_by_key(|e| e.0) {
        return (status, Some(name));
    }
    if let Some(found) = GRPC_ERROR.captures(text) {
        let name = match &found[1] {
            "ResourceExhausted" => "RESOURCE_EXHAUSTED",
            "Unauthenticated" => "UNAUTHENTICATED",
            other => other,
        };
        return (None, Some(name.to_string()));
    }
    if text.contains("\"error\"") {
        return (
            JSON_CODE.captures(text).and_then(|c| code(&c[1])),
            JSON_STATUS.captures(text).map(|c| c[1].to_string()),
        );
    }
    (None, None)
}

fn api_failure(text: &str, now_ms: i64) -> AntigravityTurnFailure {
    let (status, name) = api_status(text);
    let name = name.as_deref();
    let has_reason = |wanted: &[&str]| {
        REASON
            .captures_iter(text)
            .any(|found| wanted.contains(&&found[1]))
    };
    let lower = text.to_ascii_lowercase();
    let exhausted = has_reason(&[
        "QUOTA_EXHAUSTED",
        "NON_RETRYABLE_QUOTA_EXCEEDED",
        "INSUFFICIENT_G1_CREDITS_BALANCE",
    ]) || QUOTA_WORDING.iter().any(|wording| lower.contains(wording));
    // A model the server has no capacity for says nothing about the account.
    let overloaded = has_reason(&["MODEL_CAPACITY_EXHAUSTED"]);
    let throttled = status == Some(429) || name == Some("RESOURCE_EXHAUSTED");
    if exhausted || (throttled && !overloaded) {
        return quota(api_reset(text, now_ms));
    }
    if status == Some(401) || name == Some("UNAUTHENTICATED") {
        return AntigravityTurnFailure::AuthRequired;
    }
    AntigravityTurnFailure::Failed(shown_text(text))
}

/// The error without its structured details and any stack trace.
fn shown_text(text: &str) -> String {
    let text = text.split(", Details: [").next().unwrap_or(text);
    let text = text.split("\ngoroutine ").next().unwrap_or(text);
    text.trim().to_string()
}

fn api_reset(text: &str, now_ms: i64) -> Option<i64> {
    let delay = |field: &Regex| {
        let value = field.captures(text)?.get(1)?.as_str();
        let (ms, rest) = leading_duration(value)?;
        rest.is_empty().then(|| now_ms.saturating_add(ms))
    };
    RESET_TIMESTAMP
        .captures(text)
        .and_then(|found| timestamp(&found[1]))
        .or_else(|| delay(&RESET_DELAY))
        .or_else(|| {
            let found = RESET_IN_TEXT.find(text)?;
            let (ms, _) = leading_duration(&text[found.end()..])?;
            Some(now_ms.saturating_add(ms))
        })
        .or_else(|| delay(&RETRY_DELAY))
}

/// The `%s` of `Resets %s.`: `in 2h30m`, `on Jan 5, 2026 14:30 UTC` or a
/// timestamp.
fn resets_when(when: &str, now_ms: i64) -> Option<i64> {
    let when = when.trim();
    for prefix in ["in ", "after "] {
        if let Some(rest) = when.strip_prefix(prefix) {
            let ms = match leading_duration(rest) {
                Some((ms, "")) => ms,
                _ => relative_reset(sentence(rest))?,
            };
            return Some(now_ms.saturating_add(ms));
        }
    }
    let at = ["on ", "at "]
        .iter()
        .find_map(|prefix| when.strip_prefix(prefix))
        .unwrap_or(when);
    timestamp(at).or_else(|| absolute_reset(at))
}

fn timestamp(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|at| at.timestamp_millis())
}

/// The duration `text` starts with, in milliseconds, and the text after it.
/// Reads Go durations (`3h19m30.5s`) and the forms `3d 3h 59m` and
/// `2 hours, 30 minutes`.
fn leading_duration(text: &str) -> Option<(i64, &str)> {
    let mut total = 0.0;
    let mut rest = text;
    let mut next = text;
    let mut parts = 0;
    while let Some(found) = DURATION_PART.captures(next) {
        let after = &next[found[0].len()..];
        if after.chars().next().is_some_and(char::is_alphabetic) {
            break;
        }
        let count: f64 = found[1].parse().ok()?;
        total += count * unit_ms(&found[2].to_ascii_lowercase());
        parts += 1;
        rest = after;
        next = after.strip_prefix(',').unwrap_or(after);
        next = next.strip_prefix(' ').unwrap_or(next);
        next = next.strip_prefix("and ").unwrap_or(next);
    }
    // In range, so the cast keeps the value.
    (parts > 0 && total <= MAX_DELAY_MS).then(|| (total.round() as i64, rest))
}

fn unit_ms(unit: &str) -> f64 {
    match unit {
        "ns" | "nanosecond" | "nanoseconds" => 1e-6,
        "us" | "µs" | "μs" | "microsecond" | "microseconds" => 1e-3,
        "ms" | "millisecond" | "milliseconds" => 1.0,
        "s" | "sec" | "secs" | "second" | "seconds" => 1_000.0,
        "m" | "min" | "mins" | "minute" | "minutes" => 60_000.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3_600_000.0,
        "d" | "day" | "days" => 86_400_000.0,
        _ => 604_800_000.0,
    }
}

#[cfg(test)]
#[path = "turn_failure_tests.rs"]
mod tests;
