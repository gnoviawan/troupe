//! Antigravity inputs for the shared limit decision.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use crate::acp::antigravity_accounts::AntigravityAccountsSnapshot;
use crate::acp::claude_limit::decide::{self as shared, Candidate};

pub use crate::acp::claude_limit::decide::{
    first_with_room, plan_resume, rank_alternatives, ChatHolder, IgnoreReason, LimitContext,
    LimitDecision, ResumePlan, SHORTEST_WINDOW,
};

/// Every Account of `snapshot` except `exclude`, ready when its login is
/// confirmed. A usage check is only shown to the user, so no Account has a
/// known percent and the ranking keeps list order.
#[must_use]
pub fn candidates(snapshot: &AntigravityAccountsSnapshot, exclude: Option<&str>) -> Vec<Candidate> {
    snapshot
        .profiles
        .iter()
        .filter(|account| Some(account.id.as_str()) != exclude)
        .map(|account| Candidate {
            account_id: account.id.clone(),
            ready: account.signed_in == Some(true),
            percent: None,
        })
        .collect()
}

/// The shared decision, where a reset that has passed counts as unknown.
#[must_use]
pub fn decide(ctx: &LimitContext<'_>) -> LimitDecision {
    shared::decide(&LimitContext {
        resets_at: ctx.resets_at.filter(|at| *at > ctx.now),
        ..*ctx
    })
}

/// [`decide`] for an automatic resume that waits at least `min_wait`.
#[must_use]
pub fn decide_waiting(ctx: &LimitContext<'_>, min_wait: Duration) -> LimitDecision {
    match decide(ctx) {
        LimitDecision::ResumeAt { at } => LimitDecision::ResumeAt {
            at: at.max(ctx.now + min_wait),
        },
        other => other,
    }
}

/// The Account for a new worker chat of a caller on `caller`: that one when
/// it has room, else the one with room that holds the fewest live chats
/// (`load`), in list order on a tie. `None` when none has room.
#[must_use]
pub fn worker_account(
    candidates: &[Candidate],
    caller: Option<&str>,
    limited_until: &HashMap<String, SystemTime>,
    load: &HashMap<String, usize>,
    now: SystemTime,
) -> Option<String> {
    let open: Vec<String> = rank_alternatives(candidates)
        .into_iter()
        .filter(|id| limited_until.get(id).is_none_or(|until| *until <= now))
        .collect();
    if let Some(own) = open.iter().find(|id| Some(id.as_str()) == caller) {
        return Some(own.clone());
    }
    // `min_by_key` keeps the first of equals.
    open.into_iter()
        .min_by_key(|id| load.get(id).copied().unwrap_or(0))
}

#[cfg(test)]
#[path = "decide_tests.rs"]
mod tests;
