//! What a running Claude ACP adapter reports about its account's plan limits
//! and login: the limit in a failed prompt's error, the `quota/status_update`
//! snapshot and the `auth/status_update` state. Every field is optional, so
//! an older or newer adapter yields less instead of an error.

use serde_json::Value;

use super::usage::{rate_limit_info, ClaudeRateLimit, ClaudeUsageWindow};

/// ACP's "Quota exceeded", which the adapter answers a rejected turn with.
const QUOTA_EXCEEDED: i32 = -32003;
/// The internal error older adapters answer the same turn with.
const INTERNAL_ERROR: i32 = -32603;

/// The windows of the plan's own pool. A model's weekly window is a pool of
/// its own.
const PLAN_WINDOWS: [&str; 3] = ["five_hour", "seven_day", "seven_day_overage_included"];

/// Two reports of one window can name reset times a little apart.
pub const SAME_RESET_SECS: i64 = 60;

/// Unix seconds of an RFC 3339 time, rounded as the adapter rounds them.
#[must_use]
pub fn reset_seconds(text: &str) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(text).ok()?;
    Some((at.timestamp_millis() + 500).div_euclid(1000))
}

/// `limit`, read from `info`, moved to the rejected window of the plan that
/// resets last: a retry fails until each of them resets. Claude Code lists
/// them in `unifiedWindows`, which the SDK's types leave out.
#[must_use]
pub fn latest_blocking(mut limit: ClaudeRateLimit, info: &Value) -> ClaudeRateLimit {
    let in_plan = limit
        .kind
        .as_deref()
        .is_some_and(|kind| PLAN_WINDOWS.contains(&kind));
    let (true, true, Some(mut latest)) = (limit.blocks_chat(), in_plan, limit.resets_at) else {
        return limit;
    };
    let Some(windows) = info.get("unifiedWindows") else {
        return limit;
    };
    for kind in PLAN_WINDOWS {
        let Some(window) = windows.get(kind) else {
            continue;
        };
        let rejected = window.get("status").and_then(Value::as_str) == Some("rejected");
        match window.get("resetsAt").and_then(Value::as_i64) {
            Some(at) if rejected && at > latest => {
                latest = at;
                limit.resets_at = Some(at);
                limit.kind = Some(kind.to_string());
                limit.percent = window
                    .get("utilization")
                    .and_then(Value::as_f64)
                    .map(|used| (used * 100.0).clamp(0.0, 100.0));
            }
            _ => {}
        }
    }
    limit
}

/// The limit that blocks the chat, from a failed prompt's JSON-RPC error.
/// `data.resetsAt` (RFC 3339) is the latest blocking window and wins over the
/// reset of the window Claude Code named. `None` for any other error, and for
/// a `rateLimit` that does not block: the adapter can attach an older,
/// allowed one to a later turn's error.
#[must_use]
pub fn limit_of_error(code: Option<i32>, data: Option<&Value>) -> Option<ClaudeRateLimit> {
    if !matches!(code?, QUOTA_EXCEEDED | INTERNAL_ERROR) {
        return None;
    }
    let data = data?;
    let text = |key: &str| data.get(key).and_then(Value::as_str);
    if text("errorKind") != Some("rate_limit") {
        return None;
    }
    let info = data.get("rateLimit")?;
    let mut limit = rate_limit_info(info).filter(ClaudeRateLimit::blocks_chat)?;
    let Some(at) = text("resetsAt").and_then(reset_seconds) else {
        return Some(latest_blocking(limit, info));
    };
    limit.resets_at = Some(at);
    if let (Some("plan"), Some(meter)) = (text("poolId"), text("meterId")) {
        if PLAN_WINDOWS.contains(&meter) && limit.kind.as_deref() != Some(meter) {
            limit.kind = Some(meter.to_string());
            limit.percent = None;
        }
    }
    Some(limit)
}

/// Whether `next` says more than `sent`, the limit already reported in the
/// same turn: only a later reset does.
#[must_use]
pub fn extends(sent: &ClaudeRateLimit, next: &ClaudeRateLimit) -> bool {
    match (sent.resets_at, next.resets_at) {
        (Some(sent), Some(next)) => next > sent.saturating_add(SAME_RESET_SECS),
        (None, Some(_)) => true,
        _ => false,
    }
}

/// The weekly window of each model in `model_scoped`, as the adapter's
/// `/usage` reads them. Empty when the SDK lists none.
#[must_use]
pub fn model_scoped_windows(rate_limits: &Value) -> Vec<ClaudeUsageWindow> {
    rate_limits
        .get("model_scoped")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let name = row.get("display_name")?.as_str()?.trim();
            Some(scoped_window(
                (!name.is_empty()).then(|| name.to_string())?,
                row.get("utilization")?.as_f64()?,
                row.get("resets_at")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                None,
            ))
        })
        .collect()
}

/// Whether `rate_limits` lists `model_scoped` rows at all.
#[must_use]
pub fn lists_model_scoped(rate_limits: &Value) -> bool {
    rate_limits
        .get("model_scoped")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
}

/// Add the `model_scoped` windows that `windows` does not hold.
pub fn add_model_scoped(windows: &mut Vec<ClaudeUsageWindow>, rate_limits: &Value) {
    for window in model_scoped_windows(rate_limits) {
        if !windows.iter().any(|known| same_kind(known, &window)) {
            windows.push(window);
        }
    }
}

fn scoped_window(scope: String, percent: f64, resets_at: Option<String>) -> ClaudeUsageWindow {
    ClaudeUsageWindow {
        kind: "weekly_scoped".to_string(),
        group: Some("weekly".to_string()),
        scope: Some(scope),
        percent: percent.clamp(0.0, 100.0),
        resets_at,
        severity: None,
    }
}

/// Lowercase letters and digits, as the adapter writes a model in a pool id.
fn slug(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// Whether two readings are of the same window, whenever it resets.
#[must_use]
pub fn same_kind(a: &ClaudeUsageWindow, b: &ClaudeUsageWindow) -> bool {
    a.kind == b.kind && a.scope.as_deref().map(slug) == b.scope.as_deref().map(slug)
}

/// The windows of a `quota/status_update`. Extra usage is not a plan window.
/// `seven_day_overage_included` is left out: it is a model's window that
/// names no model, and the usage read that follows names it.
#[must_use]
pub fn windows_from_quota(params: &Value) -> Vec<ClaudeUsageWindow> {
    let mut windows = Vec::new();
    let pools = params.get("pools").and_then(Value::as_array);
    for pool in pools.into_iter().flatten() {
        let Some(pool_id) = pool.get("poolId").and_then(Value::as_str) else {
            continue;
        };
        let meters = pool.get("meters").and_then(Value::as_array);
        for meter in meters.into_iter().flatten() {
            let Some(window) = window_of_meter(pool, pool_id, meter) else {
                continue;
            };
            if !windows.iter().any(|known| same_kind(known, &window)) {
                windows.push(window);
            }
        }
    }
    windows
}

fn window_of_meter(pool: &Value, pool_id: &str, meter: &Value) -> Option<ClaudeUsageWindow> {
    let text = |key: &str| meter.get(key).and_then(Value::as_str);
    let status = text("status");
    let percent = match (status, meter.get("usedPercent").and_then(Value::as_f64)) {
        // A rejection can come without a share, or beside an older read's.
        (Some("exceeded"), _) => 100.0,
        (_, Some(percent)) => percent.clamp(0.0, 100.0),
        (_, None) => return None,
    };
    // Written anew, so no other text of the adapter's travels on.
    let resets_at = text("resetsAt")
        .and_then(reset_seconds)
        .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    let (kind, group) = match (pool_id, text("meterId")?) {
        ("plan", "five_hour") => ("session", "session"),
        ("plan", "seven_day") => ("weekly_all", "weekly"),
        (pool_id, "seven_day") => {
            let model = pool_id.strip_prefix("seven_day_")?;
            let scope = scope_of_pool(pool, model)?;
            return Some(scoped_window(scope, percent, resets_at));
        }
        _ => return None,
    };
    Some(ClaudeUsageWindow {
        kind: kind.to_string(),
        group: Some(group.to_string()),
        scope: None,
        percent,
        resets_at,
        severity: None,
    })
}

/// The model a `seven_day_<model>` pool limits: from its label
/// (`"Fable weekly"`) when that names the same model, else from the id.
fn scope_of_pool(pool: &Value, model: &str) -> Option<String> {
    let plain = !model.is_empty()
        && model.len() <= 40
        && model
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !plain {
        return None;
    }
    let label = pool
        .get("label")
        .and_then(Value::as_str)
        .and_then(|label| label.strip_suffix(" weekly"))
        .filter(|label| {
            slug(label) == slug(model)
                && label
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " .-_".contains(c))
        });
    Some(label.map_or_else(
        || {
            model
                .split('_')
                .filter(|word| !word.is_empty())
                .map(|word| word[..1].to_uppercase() + &word[1..])
                .collect::<Vec<_>>()
                .join(" ")
        },
        str::to_string,
    ))
}

/// `known` with the readings of `live` laid over it. A report can hold only
/// some windows, so the others stay. An agent can repeat what it read before
/// another agent used more, so a lower share before the same reset is not
/// taken.
#[must_use]
pub fn merge_windows(
    known: &[ClaudeUsageWindow],
    live: Vec<ClaudeUsageWindow>,
) -> Vec<ClaudeUsageWindow> {
    let reset = |w: &ClaudeUsageWindow| w.resets_at.as_deref().and_then(reset_seconds);
    let mut merged = known.to_vec();
    for mut window in live {
        let Some(old) = merged.iter_mut().find(|old| same_kind(old, &window)) else {
            merged.push(window);
            continue;
        };
        let same_reset = matches!(
            (reset(old), reset(&window)),
            (Some(a), Some(b)) if (a - b).abs() <= SAME_RESET_SECS
        );
        if same_reset {
            // Less than a point more is the rounding of two sources.
            let gained = window.percent - old.percent;
            if gained <= 0.0 || (gained < 1.0 && window.percent < 100.0) {
                continue;
            }
            window.resets_at.clone_from(&old.resets_at);
        }
        window.scope.clone_from(&old.scope);
        window.group = old.group.clone().or(window.group);
        window.severity.clone_from(&old.severity);
        *old = window;
    }
    merged
}

/// How a running agent is signed in, without who it is signed in as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveAuthKind {
    Account,
    ApiKey,
    Gateway,
    External,
    Other,
}

/// What the host keeps of an auth report. Emails, organizations, labels and
/// details are never read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveAuth {
    SignedOut,
    SignedIn {
        kind: LiveAuthKind,
        /// One of the known plans.
        plan: Option<&'static str>,
    },
}

impl LiveAuth {
    /// An `auth/status_update`; `None` for `unknown` and for other shapes.
    #[must_use]
    pub fn of_update(params: &Value) -> Option<Self> {
        match params.get("state")?.as_str()? {
            "unauthenticated" => Some(Self::SignedOut),
            "authenticated" => {
                let accounts = params.get("accounts").and_then(Value::as_array);
                let accounts = accounts.map_or(&[][..], Vec::as_slice);
                let account = accounts
                    .iter()
                    .find(|a| a.get("active").and_then(Value::as_bool) == Some(true))
                    .or_else(|| accounts.first());
                let meta = account.and_then(|a| a.pointer("/_meta/claudeCode"));
                let text = |key: &str| meta?.get(key)?.as_str();
                Some(Self::signed_in(text("kind"), text("plan")))
            }
            _ => None,
        }
    }

    /// The older `_auth/status_update`.
    #[must_use]
    pub fn of_legacy_update(params: &Value) -> Option<Self> {
        let status = params.get("authStatus")?;
        match status.get("kind")?.as_str()? {
            "none" => Some(Self::SignedOut),
            kind => Some(Self::signed_in(
                Some(kind),
                status.pointer("/account/plan").and_then(Value::as_str),
            )),
        }
    }

    fn signed_in(kind: Option<&str>, plan: Option<&str>) -> Self {
        let kind = match kind {
            Some("account") => LiveAuthKind::Account,
            Some("api_key") => LiveAuthKind::ApiKey,
            Some("gateway") => LiveAuthKind::Gateway,
            Some("external") => LiveAuthKind::External,
            _ => LiveAuthKind::Other,
        };
        Self::SignedIn {
            kind,
            plan: plan.and_then(known_plan),
        }
    }
}

/// `"max"` and `"Claude Max"` are the same plan. Any other text is dropped.
fn known_plan(plan: &str) -> Option<&'static str> {
    let lower = plan.trim().to_lowercase();
    let name = lower.strip_prefix("claude ").unwrap_or(&lower).trim();
    ["free", "pro", "max", "team", "enterprise"]
        .into_iter()
        .find(|known| *known == name)
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
