//! Codex inputs for the shared limit decision.

use crate::acp::claude_limit::decide::Candidate;
use crate::acp::codex_accounts::quota::reset_secs;
use crate::acp::codex_accounts::usage::{CodexAccountUsage, CodexUsageStatus, CodexUsageWindow};
use crate::acp::codex_accounts::CodexAccountsSnapshot;

pub use crate::acp::claude_limit::decide::{
    decide, first_with_room, plan_resume, rank_alternatives, ChatHolder, IgnoreReason,
    LimitContext, LimitDecision, ResumePlan, SHORTEST_WINDOW,
};

/// Every Account of `snapshot` except `exclude`, with its readiness and the
/// percent used of its most used window.
#[must_use]
pub fn candidates(
    snapshot: &CodexAccountsSnapshot,
    usage: &[CodexAccountUsage],
    exclude: Option<&str>,
) -> Vec<Candidate> {
    snapshot
        .profiles
        .iter()
        .filter(|account| Some(account.id.as_str()) != exclude)
        .map(|account| {
            let read = usage.iter().find(|u| u.account_id == account.id);
            Candidate {
                account_id: account.id.clone(),
                ready: account.signed_in == Some(true)
                    && read.is_none_or(|u| u.status != CodexUsageStatus::SignedOut),
                percent: most_used(read).map(|(percent, _)| percent),
            }
        })
        .collect()
}

/// The percent used of the most used window, and when it resets.
#[must_use]
pub fn most_used(usage: Option<&CodexAccountUsage>) -> Option<(f64, Option<&str>)> {
    most_used_at(usage, chrono::Utc::now().timestamp())
}

/// [`most_used`] at `now` (epoch seconds).
#[must_use]
pub fn most_used_at(usage: Option<&CodexAccountUsage>, now: i64) -> Option<(f64, Option<&str>)> {
    let window = fullest_window(usage, now)?;
    if has_reset(window, now) {
        return Some((0.0, None));
    }
    Some((window.percent, window.resets_at.as_deref()))
}

/// The most used window at `now`, the first on a tie. A window that has reset
/// counts as unused, so it is picked only when no open window has any use.
#[must_use]
pub fn fullest_window(usage: Option<&CodexAccountUsage>, now: i64) -> Option<&CodexUsageWindow> {
    let usage = usage.filter(|u| u.status == CodexUsageStatus::Ok)?;
    let rank = |window: &CodexUsageWindow| {
        if has_reset(window, now) {
            -1.0
        } else {
            window.percent
        }
    };
    usage.windows.iter().reduce(|top, window| {
        if rank(window) > rank(top) {
            window
        } else {
            top
        }
    })
}

/// The window's reset has passed at `now` (epoch seconds).
#[must_use]
pub fn has_reset(window: &CodexUsageWindow, now: i64) -> bool {
    reset_secs(window.resets_at.as_deref()).is_some_and(|reset| reset <= now)
}

#[cfg(test)]
#[path = "decide_tests.rs"]
mod tests;
