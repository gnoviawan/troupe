//! How long a good usage read stands in for later probes that fail, and the
//! fresh read the limit supervisor asks for.

use super::usage::{remember, CachedUsage};
use super::CodexAgentService;
use crate::acp::codex_accounts::quota::reset_secs;
use crate::acp::codex_accounts::usage::{
    usage_from_verdict, CodexAccountUsage, CodexUsageStatus, NO_PLAN_LIMITS,
};
use crate::acp::codex_accounts::CodexAccountStore;

/// The longest a good read stands in for failed probes: one 5-hour window.
const KEEP_MAX_SECS: i64 = 5 * 60 * 60;

/// Whether `kept`, a good read, still stands in for `failed` (both times are
/// epoch ms). It does not once it is too old, once every window of it has
/// reset, or when the login has no plan limits any more.
pub(super) fn still_good(kept: &CodexAccountUsage, failed: &CodexAccountUsage) -> bool {
    if failed.message.as_deref() == Some(NO_PLAN_LIMITS) {
        return false;
    }
    let age = failed.checked_at.saturating_sub(kept.checked_at) / 1000;
    if age >= KEEP_MAX_SECS {
        return false;
    }
    let now = failed.checked_at / 1000;
    kept.windows.is_empty()
        || kept
            .windows
            .iter()
            .any(|window| match reset_secs(window.resets_at.as_deref()) {
                Some(reset) => reset > now,
                None => window
                    .window_duration_mins
                    .is_none_or(|mins| age < mins.saturating_mul(60)),
            })
}

impl CodexAgentService {
    /// The cached usage of one Account, without a probe.
    pub(crate) fn cached_usage(&self, account_id: &str) -> Option<CodexAccountUsage> {
        let cache = self.usage_cache.lock();
        cache.get(account_id).map(CachedUsage::usage)
    }

    /// Probe one Account now, past the 60-second interval of
    /// [`Self::accounts_usage`]. A turn that just reached a limit needs a read
    /// from after that turn. Returns the read the cache then holds.
    pub(crate) async fn fresh_usage(&self, account_id: &str) -> Option<CodexAccountUsage> {
        let store = self.account_store().ok()?;
        let home = store
            .config_dir(account_id)
            .or_else(CodexAccountStore::host_shared_dir)?;
        // Never before the read it replaces, which `remember` would keep.
        let after = self
            .cached_usage(account_id)
            .map_or(0, |usage| usage.checked_at + 1);
        let checked_at = chrono::Utc::now().timestamp_millis().max(after);
        let verdict = self.usage_probe.probe(&home).await;
        let usage = usage_from_verdict(account_id, verdict, checked_at);
        if usage.status == CodexUsageStatus::Ok {
            log::info!("[codex-accounts] read the usage of a limited account again");
        } else {
            log::warn!("[codex-accounts] could not read the usage of a limited account again");
        }
        let mut cache = self.usage_cache.lock();
        remember(&mut cache, usage);
        cache.get(account_id).map(CachedUsage::usage)
    }
}

#[cfg(test)]
#[path = "usage_keep_tests.rs"]
mod tests;
