//! Claude readiness in Rune. A login the host confirmed wins over a usage read that says
//! signed out: the read can be older than the login, and an older host reports a login
//! without a plan (a token, a cloud provider, a Console key) that way.

use serde_json::Value;

use super::{Provider, Readiness};

/// The note under a signed-in Claude account whose usage read says signed out.
pub const USAGE_UNAVAILABLE: &str = "Usage is unavailable for this login.";

fn usage_status(usage: Option<&Value>) -> Option<&str> {
    usage?.get("status")?.as_str()
}

impl Readiness {
    /// [`Readiness::of`] for an account of `provider`. Codex and Antigravity keep that rule.
    #[must_use]
    pub fn of_provider(provider: Provider, account: &Value, usage: Option<&Value>) -> Self {
        if provider == Provider::Claude && account.get("signedIn").and_then(Value::as_bool) == Some(true) {
            return Self::Ready;
        }
        Self::of(account, usage)
    }
}

/// Whether a Claude usage read that reached a signed-in row has nothing to show because it
/// says signed out.
#[must_use]
pub fn claude_usage_contradicts(usage: Option<&Value>) -> bool {
    usage_status(usage) == Some("signed_out")
}

/// Why a Claude row has no plan limits: the host's own words when it gave some.
#[must_use]
pub fn claude_usage_note(usage: &Value) -> Option<String> {
    match usage_status(Some(usage))? {
        "signed_out" => Some(USAGE_UNAVAILABLE.to_owned()),
        "unavailable" => Some(match usage.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()) {
            Some(message) => format!("{}.", message.trim_end_matches('.')),
            None => "This login has no plan limits to show.".to_owned(),
        }),
        _ => None,
    }
}

#[cfg(test)]
#[path = "claude_readiness_tests.rs"]
mod tests;
