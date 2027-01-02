//! What running Claude agents report, taken into the usage cache of the
//! Account they run on.

use super::{CachedRead, UsageBook};
use crate::acp::claude_accounts::live::{merge_windows, LiveAuth, LiveAuthKind};
use crate::acp::claude_accounts::usage::{
    ClaudeAccountUsage, ClaudeUsageStatus, ClaudeUsageWindow,
};
use crate::acp::claude_agent::ClaudeAgentService;

/// What changed for an Account.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LiveChange {
    Usage(ClaudeAccountUsage),
    /// The cached read is gone: the next read probes again.
    Invalidated(String),
}

impl UsageBook {
    /// Lay `live` over the Account's cached read. The read keeps the age of
    /// its probe, so a report of one window does not put off the next probe.
    fn take_live(
        &self,
        account_id: &str,
        live: Vec<ClaudeUsageWindow>,
        plan: Option<&str>,
    ) -> Option<ClaudeAccountUsage> {
        let mut entries = self.entries.lock();
        let entry = entries.entry(account_id.to_string()).or_default();
        let known = entry
            .last
            .as_ref()
            .filter(|read| read.usage.status == ClaudeUsageStatus::Ok);
        let before = known.map_or(&[][..], |read| read.usage.windows.as_slice());
        let windows = merge_windows(before, live.clone());
        if entry.running.is_some() {
            entry.live = merge_windows(&entry.live, live);
        }
        if windows == before {
            return None;
        }
        // Clients keep the newest of two reports by this time.
        let checked_at = chrono::Utc::now()
            .timestamp_millis()
            .max(entry.last.as_ref().map_or(0, |r| r.usage.checked_at + 1));
        let usage = ClaudeAccountUsage {
            account_id: account_id.to_string(),
            status: ClaudeUsageStatus::Ok,
            subscription_type: known
                .and_then(|read| read.usage.subscription_type.clone())
                .or_else(|| plan.map(str::to_string)),
            windows,
            checked_at,
            message: None,
        };
        // Without a good probe behind it, the next read still probes.
        let (attempted_at, probed_at) =
            known.map_or((0, 0), |read| (read.attempted_at, read.probed_at));
        entry.last = Some(CachedRead {
            usage: usage.clone(),
            attempted_at,
            probed_at,
        });
        Some(usage)
    }

    /// Drop the cached read. Returns whether there was one.
    fn invalidate(&self, account_id: &str) -> bool {
        self.entries.lock().remove(account_id).is_some()
    }
}

/// A finished probe with the reports that arrived while it ran.
pub(super) fn with_live(
    mut usage: ClaudeAccountUsage,
    live: Vec<ClaudeUsageWindow>,
    previous: Option<&CachedRead>,
) -> ClaudeAccountUsage {
    if live.is_empty() || usage.status != ClaudeUsageStatus::Ok {
        return usage;
    }
    usage.windows = merge_windows(&usage.windows, live);
    if let Some(previous) = previous {
        usage.checked_at = usage.checked_at.max(previous.usage.checked_at + 1);
    }
    usage
}

impl ClaudeAgentService {
    /// Take the quota a running agent reported for `account_id`.
    pub(crate) fn take_live_quota(
        &self,
        account_id: &str,
        windows: Vec<ClaudeUsageWindow>,
        auth: Option<LiveAuth>,
    ) -> Option<LiveChange> {
        let plan = match auth {
            // The limits of another credential are not the Account's.
            Some(LiveAuth::SignedIn {
                kind: LiveAuthKind::ApiKey | LiveAuthKind::Gateway | LiveAuthKind::External,
                ..
            }) => return None,
            Some(LiveAuth::SignedIn { plan, .. }) => plan,
            _ => None,
        };
        if windows.is_empty() {
            return None;
        }
        let usage = self.usage.take_live(account_id, windows, plan)?;
        log::info!("[claude-accounts] a running agent reported new plan limits");
        Some(LiveChange::Usage(usage))
    }

    /// Take the login state a running agent reported for `account_id`. A lost
    /// or changed login drops the cached read; the host's own probes then say
    /// what holds, since the adapter also reports a login without a plan as
    /// signed out.
    pub(crate) fn take_live_auth(
        &self,
        account_id: &str,
        before: Option<LiveAuth>,
        now: LiveAuth,
    ) -> Option<LiveChange> {
        let why = match (before, now) {
            (Some(LiveAuth::SignedOut), LiveAuth::SignedOut) => return None,
            (_, LiveAuth::SignedOut) => "lost its login",
            (Some(LiveAuth::SignedIn { kind: was, .. }), LiveAuth::SignedIn { kind, .. })
                if was != kind =>
            {
                "changed its kind of login"
            }
            _ => {
                self.usage.forget_signed_out(account_id);
                return None;
            }
        };
        if !self.usage.invalidate(account_id) {
            log::debug!("[claude-accounts] a running agent {why}; no usage was cached");
            return None;
        }
        log::info!("[claude-accounts] a running agent {why}; dropped its cached usage");
        Some(LiveChange::Invalidated(account_id.to_string()))
    }
}

#[cfg(test)]
#[path = "live_usage_tests.rs"]
mod tests;
