//! The limit a Claude chat holds after a failed turn. The host reports a limit as
//! `limitReached` on a `usage_update`, and the adapter names it again in the turn's error
//! (`data.resetsAt`, `data.rateLimit`). Both can arrive in either order, so two reports of a
//! limit merge into the one that resets last.

use serde_json::{Map, Value, json};

use super::import::date_parse;
use super::js;

/// Two reports of one window can name reset times a little apart.
const SAME_RESET_S: f64 = 60.0;

const PLAN_WINDOWS: [&str; 3] = ["five_hour", "seven_day", "seven_day_overage_included"];

fn is_claude_error(data: &Map<String, Value>) -> bool {
    data.get("errorKind").and_then(Value::as_str) == Some("rate_limit")
}

fn seconds(value: Option<&Value>) -> Option<f64> {
    js::finite(value).filter(|at| *at > 0.0)
}

/// The reset of a stored limit that still blocks the chat.
fn blocking_reset(limit: &Value, now_ms: f64) -> Option<f64> {
    if !blocks(limit) {
        return None;
    }
    seconds(limit.get("resetsAt")).filter(|at| at * 1000.0 > now_ms)
}

fn blocks(limit: &Value) -> bool {
    limit.get("status").and_then(Value::as_str) == Some("rejected")
        && limit.get("overageInUse").and_then(Value::as_bool) != Some(true)
}

fn percent(window: &Value) -> Value {
    js::finite(window.get("utilization")).map_or(Value::Null, |used| json!((used * 100.0).clamp(0.0, 100.0)))
}

/// The limit that blocks the chat, read from a Claude prompt error's `data`. The top-level
/// `resetsAt` (RFC 3339) is the latest blocking window and wins. `None` for other errors and
/// for a `rateLimit` that does not block: the adapter can attach an older, allowed one.
pub(crate) fn of_error(data: &Map<String, Value>) -> Option<Value> {
    if !is_claude_error(data) {
        return None;
    }
    let info = data.get("rateLimit")?;
    let flag = |key: &str| info.get(key).and_then(Value::as_bool) == Some(true);
    let overage = matches!(info.get("overageStatus").and_then(Value::as_str), Some("allowed" | "allowed_warning"))
        || flag("isUsingOverage")
        || flag("overageInUse");
    if info.get("status").and_then(Value::as_str) != Some("rejected") || overage {
        return None;
    }
    let mut kind = info.get("rateLimitType").and_then(Value::as_str);
    let mut reset = seconds(info.get("resetsAt"));
    let mut used = percent(info);
    let top = data.get("resetsAt").and_then(Value::as_str).and_then(date_parse).filter(|ms| *ms > 0);
    if let Some(ms) = top {
        reset = Some(((ms + 500).div_euclid(1000)) as f64);
        let meter = data.get("meterId").and_then(Value::as_str).filter(|m| PLAN_WINDOWS.contains(m));
        if data.get("poolId").and_then(Value::as_str) == Some("plan") && meter.is_some() && meter != kind {
            kind = meter;
            used = Value::Null;
        }
    } else if let (Some(mut latest), true, Some(windows)) =
        (reset, kind.is_some_and(|k| PLAN_WINDOWS.contains(&k)), info.get("unifiedWindows"))
    {
        for name in PLAN_WINDOWS {
            let Some(window) = windows.get(name) else { continue };
            if window.get("status").and_then(Value::as_str) == Some("rejected")
                && let Some(at) = seconds(window.get("resetsAt")).filter(|at| *at > latest)
            {
                latest = at;
                (kind, reset, used) = (Some(name), Some(at), percent(window));
            }
        }
    }
    Some(json!({
        "status": "rejected",
        "resetsAt": reset,
        "kind": kind,
        "percent": used,
        "overageInUse": false,
    }))
}

/// Whether a Claude error names a limit that blocks the chat, whatever its message says.
pub(crate) fn names_limit(data: &Map<String, Value>) -> bool {
    of_error(data).is_some()
}

/// The limit to hold when `next` arrives over `held`: the one that resets last. On the same
/// reset the held one stays, so the order of the two does not matter.
pub(crate) fn merged(held: Option<&Value>, next: Value, now_ms: f64) -> Value {
    let Some(held) = held.filter(|_| blocks(&next)) else { return next };
    let Some(kept) = blocking_reset(held, now_ms) else { return next };
    match seconds(next.get("resetsAt")) {
        Some(at) if at > kept + SAME_RESET_S => next,
        _ => held.clone(),
    }
}

/// The limit a failed turn leaves. `fallback` is what its message alone says. Only Claude's
/// errors and chats merge; other agents' errors replace the stored limit.
pub(crate) fn after_error(
    held: Option<&Value>,
    fallback: Value,
    data: Option<&Value>,
    config_id: Option<&str>,
    now_ms: f64,
) -> Value {
    let data = data.and_then(Value::as_object);
    let claude = data.is_some_and(is_claude_error) || config_id == Some("acp-registry:claude-acp");
    if !claude {
        return fallback;
    }
    let next = match data.and_then(of_error) {
        Some(mut limit) => {
            if limit["kind"].is_null() {
                limit["kind"] = fallback.get("kind").cloned().unwrap_or(Value::Null);
            }
            limit
        }
        None => fallback,
    };
    merged(held, next, now_ms)
}
