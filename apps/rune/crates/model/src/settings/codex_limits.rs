//! What the Codex limit dock shows beyond React's `codexDisplayLimit`: credits that pay past a
//! full window, the latest reset of several full windows, and the reset and meter a quota error
//! names.

use serde_json::{Value, json};

use super::account_chip::{iso_ms, most_used, ok_windows};
use super::limits::RateLimit;

/// The ACP error code of an exhausted quota.
const QUOTA_EXCEEDED: f64 = -32003.0;
/// Two reports of one window can name reset times a little apart.
const SAME_RESET_S: f64 = 60.0;

/// The limit a Codex chat shows.
#[derive(Clone, Debug, PartialEq)]
pub struct CodexLimit {
    pub limit: RateLimit,
    /// Only a usage read says so: no turn was refused.
    pub from_usage: bool,
    /// The window is full and credits pay for more use.
    pub on_credits: bool,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn percent(w: &Value) -> f64 {
    w.get("percent").and_then(Value::as_f64).unwrap_or(0.0)
}

fn seconds(iso: Option<&str>) -> Option<f64> {
    iso_ms(iso).map(|ms| (ms / 1000.0).floor())
}

fn reset_of(w: &Value) -> Option<f64> {
    seconds(text(w, "resetsAt"))
}

fn kind_of(w: &Value) -> &'static str {
    match text(w, "kind") {
        Some("weekly") => "seven_day",
        Some("monthly") => "monthly",
        _ => "five_hour",
    }
}

/// Whether the Account's credits pay for use past its windows.
#[must_use]
pub fn credits_cover(usage: Option<&Value>) -> bool {
    usage
        .filter(|u| text(u, "status") == Some("ok"))
        .and_then(|u| u.get("credits"))
        .and_then(|c| text(c, "state"))
        == Some("available")
}

/// Adds what a Codex quota error says to the live `limit` made from it: its ISO `resetsAt`,
/// `poolId` and `meterId`. Other errors leave `limit` as it is.
pub fn carry_quota_error(limit: &mut Value, code: Option<f64>, data: Option<&Value>) {
    let Some(data) = data.filter(|d| d.is_object()) else { return };
    if code != Some(QUOTA_EXCEEDED) || text(data, "errorKind") != Some("quota_exhausted") {
        return;
    }
    if let Some(at) = seconds(text(data, "resetsAt")) {
        limit["resetsAt"] = json!(at);
    }
    for key in ["poolId", "meterId"] {
        if let Some(id) = text(data, key) {
            limit[key] = json!(id);
        }
    }
}

/// The windows that have not reset.
fn open_windows(usage: Option<&Value>, now_ms: f64) -> Vec<Value> {
    ok_windows(usage).into_iter().filter(|w| reset_of(w).is_none_or(|at| at * 1000.0 > now_ms)).collect()
}

/// The full window that resets last, else the most used one.
fn binding<'a>(windows: &[&'a Value]) -> Option<&'a Value> {
    let top = windows[most_used(windows)?];
    if percent(top) < 100.0 {
        return Some(top);
    }
    let later = |a: &Value, b: &Value| reset_of(b).unwrap_or(f64::MIN) > reset_of(a).unwrap_or(f64::MIN);
    Some(windows.iter().copied().filter(|w| percent(w) >= 100.0).fold(top, |last, w| if later(last, w) { w } else { last }))
}

/// The window a refusal is about.
fn refused_window<'a>(raw: &Value, live: &RateLimit, windows: &[&'a Value]) -> Option<&'a Value> {
    if text(raw, "poolId").is_some_and(|pool| pool != "codex") {
        return None;
    }
    let by_meter = text(raw, "meterId").and_then(|meter| windows.iter().copied().find(|w| text(w, "meterId") == Some(meter)));
    let by_reset = || {
        let at = live.resets_at?;
        windows.iter().copied().find(|w| reset_of(w).is_some_and(|r| (r - at).abs() <= SAME_RESET_S))
    };
    by_meter.or_else(by_reset).or_else(|| binding(windows))
}

/// The limit of a Codex chat: a refused turn first, else the usage read's window from 80%.
#[must_use]
pub fn codex_limit(live: Option<&Value>, usage: Option<&Value>, now_ms: f64) -> Option<CodexLimit> {
    let open = open_windows(usage, now_ms);
    let windows: Vec<&Value> = open.iter().collect();
    let refused = live.and_then(|raw| Some((raw, RateLimit::from_value(raw)?))).filter(|(_, l)| l.status == "rejected" && !l.passed(now_ms));
    if let Some((raw, live)) = refused {
        let window = refused_window(raw, &live, &windows);
        // A reset only from the window the refusal names.
        let same = window.filter(|w| live.kind.as_deref().is_none_or(|k| k == kind_of(w)));
        let cap = (text(raw, "poolId") == Some("credits") && text(raw, "meterId") == Some("spend_cap")).then_some("monthly");
        let kind = live.kind.or_else(|| cap.or(window.map(kind_of)).map(str::to_owned));
        let limit = RateLimit {
            status: "rejected".into(),
            resets_at: live.resets_at.or_else(|| same.and_then(reset_of)),
            kind,
            percent: Some(live.percent.or_else(|| window.map(percent)).unwrap_or(100.0)),
            overage_in_use: false,
        };
        return Some(CodexLimit { limit, from_usage: false, on_credits: false });
    }
    let window = binding(&windows)?;
    let p = percent(window);
    if p < 80.0 {
        return None;
    }
    let on_credits = p >= 100.0 && credits_cover(usage);
    let limit = RateLimit {
        status: if p >= 100.0 && !on_credits { "rejected" } else { "allowed_warning" }.into(),
        resets_at: reset_of(window),
        kind: Some(kind_of(window).to_owned()),
        percent: Some(p),
        overage_in_use: on_credits,
    };
    Some(CodexLimit { limit, from_usage: true, on_credits })
}

/// The key a dismissed at-limit notice is kept under.
#[must_use]
pub fn notice_dismiss_key(session_id: &str, account_id: &str, limit: &RateLimit) -> String {
    format!("usage:{account_id}:{}", super::limits::dismiss_key(session_id, limit))
}

/// The warning's line while credits pay for more use.
#[must_use]
pub fn credits_body(reset: Option<String>) -> String {
    const COVER: &str = "Credits cover more use.";
    reset.map_or_else(|| COVER.to_owned(), |reset| format!("{reset} {COVER}"))
}

#[cfg(test)]
#[path = "codex_limits_tests.rs"]
mod tests;
