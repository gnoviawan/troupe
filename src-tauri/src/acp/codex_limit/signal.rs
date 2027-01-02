//! What a limit signal says, and which window and reset it stands for.

use serde_json::Value;

use super::decide::{fullest_window, has_reset};
use crate::acp::codex_accounts::quota::{reset_secs, CodexPoolState};
use crate::acp::codex_accounts::usage::{CodexAccountUsage, CodexUsageStatus, CodexUsageWindow};

/// Two reports of one window can name reset times a little apart.
const SAME_RESET_SECS: i64 = 60;

/// The allowance a quota error names. Older adapters name none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Named {
    pool_id: Option<String>,
    meter_id: Option<String>,
    /// Epoch seconds.
    resets_at: Option<i64>,
}

impl Named {
    pub(super) fn from_data(data: &Value) -> Self {
        let text = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_string);
        Self {
            pool_id: text("poolId"),
            meter_id: text("meterId"),
            resets_at: reset_secs(text("resetsAt").as_deref()),
        }
    }

    fn reset_ahead(&self, now: i64) -> Option<i64> {
        self.resets_at.filter(|reset| *reset > now)
    }

    /// The error names the main plan allowance, or names none.
    fn is_plan(&self) -> bool {
        self.pool_id.as_deref().is_none_or(|pool| pool == "codex")
    }
}

/// When the limit ends and which window it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Resolved {
    /// Epoch seconds.
    pub resets_at: Option<i64>,
    /// A window kind [`super::window_name`] knows.
    pub window: Option<String>,
}

fn ok(usage: Option<&CodexAccountUsage>) -> Option<&CodexAccountUsage> {
    usage.filter(|read| read.status == CodexUsageStatus::Ok)
}

fn reset_of(window: &CodexUsageWindow) -> Option<i64> {
    reset_secs(window.resets_at.as_deref())
}

fn full_windows(usage: &CodexAccountUsage, now: i64) -> impl Iterator<Item = &CodexUsageWindow> {
    usage
        .windows
        .iter()
        .filter(move |window| window.percent >= 100.0 && !has_reset(window, now))
}

/// The full window that resets last: a weekly window can still be exhausted
/// after the 5-hour window resets.
fn blocking_window(usage: &CodexAccountUsage, now: i64) -> Option<&CodexUsageWindow> {
    full_windows(usage, now).reduce(|last, window| {
        if reset_of(window) > reset_of(last) {
            window
        } else {
            last
        }
    })
}

/// The usage read confirms that the Account cannot go on: a window is full or
/// Codex says the plan is spent, and no credits cover it.
pub(super) fn confirms_exhaustion(usage: Option<&CodexAccountUsage>, now: i64) -> bool {
    ok(usage).is_some_and(|usage| {
        !usage.credits_cover()
            && (usage.pool_state == Some(CodexPoolState::Exhausted)
                || full_windows(usage, now).next().is_some())
    })
}

/// Whether a read taken before the limit should be taken again: the error
/// names no reset and the read shows no exhaustion.
pub(super) fn needs_fresh_read(
    named: &Named,
    usage: Option<&CodexAccountUsage>,
    limited_at_ms: i64,
) -> bool {
    let now = limited_at_ms / 1000;
    named.reset_ahead(now).is_none()
        && usage.is_some_and(|read| read.checked_at < limited_at_ms)
        && ok(usage).is_some()
        && !confirms_exhaustion(usage, now)
}

/// The window the error's meter is.
fn named_window<'a>(
    named: &Named,
    usage: &'a CodexAccountUsage,
    now: i64,
) -> Option<&'a CodexUsageWindow> {
    let reset = named.reset_ahead(now);
    let by_meter = named.meter_id.as_deref().and_then(|meter| {
        usage
            .windows
            .iter()
            .find(|window| window.meter_id.as_deref() == Some(meter))
    });
    by_meter.or_else(|| {
        let reset = reset?;
        usage
            .windows
            .iter()
            .find(|window| reset_of(window).is_some_and(|at| (at - reset).abs() <= SAME_RESET_SECS))
    })
}

/// The reset comes from the error, else from the full window that resets
/// last, else from the fullest window. The window is the one the error names,
/// else the one the reset comes from.
pub(super) fn resolve(named: &Named, usage: Option<&CodexAccountUsage>, now: i64) -> Resolved {
    let said = named.reset_ahead(now);
    let usage = ok(usage);
    let blocking = usage.and_then(|usage| blocking_window(usage, now));
    let fullest = usage
        .and_then(|usage| fullest_window(Some(usage), now))
        .filter(|window| !has_reset(window, now) && window.percent > 0.0);
    let read = blocking.or(fullest);
    let resets_at = said.or_else(|| read.and_then(reset_of));
    let window = if named.pool_id.as_deref() == Some("credits") {
        (named.meter_id.as_deref() == Some("spend_cap")).then(|| "monthly".to_string())
    } else if named.is_plan() {
        usage
            .and_then(|usage| named_window(named, usage, now))
            .or(blocking)
            .or(fullest.filter(|_| said.is_none()))
            .map(|window| window.kind.clone())
    } else {
        // One model's own allowance: the plan windows do not describe it.
        None
    };
    Resolved { resets_at, window }
}

#[cfg(test)]
#[path = "signal_tests.rs"]
mod tests;
