//! The Browser settings pages' words (`BrowserPolicySettings.tsx`, `browser-policy-copy.ts`).
//! The policy types and the failure copy live in [`crate::browser`].

use super::policy::Failure;
use crate::browser::{describe_failure, parse_policy_failure};

/// `describeFailure(browserPolicyFailure(result))`.
#[must_use]
pub fn describe(failure: &Failure) -> String {
    describe_failure(&parse_policy_failure(&failure.code, &failure.error))
}

/// The browser policy reason of a failure, for logs (never the message).
#[must_use]
pub fn reason(failure: &Failure) -> String {
    parse_policy_failure(&failure.code, &failure.error).reason.unwrap_or_else(|| "none".into())
}

/// `clearMessage` of the Clear agent profile confirm.
#[must_use]
pub fn clear_message(sessions: u64, projects: u64) -> String {
    if sessions == 0 {
        return "The agent signs out of every site. No tabs on the shared agent profile are open right now.".into();
    }
    let chats = format!("{sessions} {}", if sessions == 1 { "chat" } else { "chats" });
    let scope = format!("{projects} {}", if projects == 1 { "project" } else { "projects" });
    format!("The agent signs out of every site and {chats} in {scope} lose their agent browser tabs.")
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
