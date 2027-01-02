//! Tells a signed-out Account from a login without plan limits.
//!
//! The SDK answers `rate_limits_available: false` with no subscription type
//! both for a config dir without a login and for logins that have no plan:
//! OAuth and auth tokens, cloud providers, Console keys, inference-only
//! tokens and credentials from `settings.json`. `claude auth status --json`
//! tells them apart.

use serde_json::Value;

use super::{ClaudeAccountUsage, ClaudeUsageStatus};

/// Whether `claude auth status --json` output reports credentials. `None`
/// when the output is not that report.
#[must_use]
pub fn parse_login_state(output: &str) -> Option<bool> {
    let status: Value = serde_json::from_str(output.trim()).ok()?;
    let logged_in = status.get("loggedIn")?.as_bool()?;
    let text = |key: &str| {
        status
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    // Older CLIs report `loggedIn: false` on a cloud provider, whose
    // credentials live outside Claude Code.
    let external = text("apiProvider").is_some_and(|provider| provider != "firstParty");
    Some(logged_in || external || text("apiKeySource").is_some())
}

/// A usage read that has no windows to show, and why.
#[must_use]
pub fn unavailable(account_id: &str, message: &str, checked_at: i64) -> ClaudeAccountUsage {
    ClaudeAccountUsage {
        account_id: account_id.to_string(),
        status: ClaudeUsageStatus::Unavailable,
        subscription_type: None,
        windows: Vec::new(),
        checked_at,
        message: Some(message.to_string()),
    }
}

/// `usage`, with a signed-out verdict turned into `unavailable` when the CLI
/// confirms a login. An unknown verdict keeps the read as it is.
#[must_use]
pub fn confirm_signed_out(
    mut usage: ClaudeAccountUsage,
    logged_in: Option<bool>,
) -> ClaudeAccountUsage {
    if usage.status == ClaudeUsageStatus::SignedOut && logged_in == Some(true) {
        log::info!("[claude-accounts] a login without plan limits has no usage to show");
        usage.status = ClaudeUsageStatus::Unavailable;
        usage.message = Some("This login has no plan limits".to_string());
    }
    usage
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
