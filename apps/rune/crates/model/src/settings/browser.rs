//! Browser policy rules and copy (`browser-policy-copy.ts` and the policy types). The host owns
//! validation and storage; these pure reads keep the Rune pages on React's words.

use serde_json::Value;

/// `BrowserActionClass`.
pub const ACTIONS: [&str; 7] = [
    "navigate",
    "local_network",
    "password_submit",
    "payment_submit",
    "upload",
    "download",
    "tainted_exfil",
];
/// `APP_PREAPPROVABLE_ACTIONS`: payment submits always ask on the shared profile.
pub const APP_PREAPPROVABLE: [&str; 4] = ["password_submit", "upload", "download", "tainted_exfil"];
/// `PROJECT_PREAPPROVABLE_ACTIONS`.
pub const PROJECT_PREAPPROVABLE: [&str; 5] = ["password_submit", "payment_submit", "upload", "download", "tainted_exfil"];

/// `ACTION_LABELS`.
#[must_use]
pub fn action_label(action: &str) -> &'static str {
    match action {
        "navigate" => "Open a site",
        "local_network" => "Open a local network address",
        "password_submit" => "Submit a password form",
        "payment_submit" => "Submit a payment form",
        "upload" => "Upload a file",
        "download" => "Download a file",
        "tainted_exfil" => "Send page data to another site",
        _ => "Unknown action",
    }
}

/// One structured failure split from the host's `<reason>: <message>` error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: String,
    pub reason: Option<String>,
    pub message: String,
}

const REASONS: [&str; 15] = [
    "invalid_origin",
    "invalid_wildcard",
    "reserved_origin",
    "preapproval_not_allowed",
    "limit_exceeded",
    "malformed_operation",
    "invalid_project_id",
    "app_scope_required",
    "project_scope_mismatch",
    "revision_conflict",
    "policy_read_only",
    "policy_store_unavailable",
    "profile_engine_unavailable",
    "profile_clear_failed",
    "storage_failed",
];

/// `browserPolicyFailure`.
#[must_use]
pub fn failure(code: &str, error: &str) -> Failure {
    if let Some((head, message)) = error.split_once(": ")
        && REASONS.contains(&head)
    {
        return Failure { code: code.into(), reason: Some(head.into()), message: message.into() };
    }
    Failure { code: code.into(), reason: None, message: error.into() }
}

/// `describeFailure`.
#[must_use]
pub fn describe_failure(failure: &Failure) -> String {
    if let Some(reason) = failure.reason.as_deref() {
        return match reason {
            "invalid_origin" => "Enter an http or https address such as https://example.com.".into(),
            "invalid_wildcard" => "Use * only as the first part of the host, as in https://*.example.com.".into(),
            "reserved_origin" => "Troupe's own addresses and local-only addresses can't be allowed.".into(),
            "preapproval_not_allowed" => "This action can't be pre-approved here.".into(),
            "limit_exceeded" => "The list is full. Remove an entry first.".into(),
            "malformed_operation" => "Troupe could not read that change.".into(),
            "invalid_project_id" => "This project is not available.".into(),
            "app_scope_required" => "This device can only change the rules for its own project.".into(),
            "project_scope_mismatch" => "This device is connected to a different project.".into(),
            "revision_conflict" => "The rules kept changing. Reload and try again.".into(),
            "policy_read_only" => "These rules were saved by a newer version of Troupe, or their file is damaged. You can read them but not change them.".into(),
            "policy_store_unavailable" => "Browser rules aren't available on this host.".into(),
            "profile_engine_unavailable" => "This build can't clear the agent browser profile yet.".into(),
            "profile_clear_failed" => "The agent browser profile could not be cleared. Try again.".into(),
            "storage_failed" => "The change could not be saved. Try again.".into(),
            _ => failure.message.clone(),
        };
    }
    match failure.code.as_str() {
        "NETWORK_ERROR" => "Could not reach the host. Check the connection.".into(),
        "UNAUTHORIZED" => "Sign in again to change browser rules.".into(),
        _ => failure.message.clone(),
    }
}

/// `clearMessage` of the clear-profile confirm.
#[must_use]
pub fn clear_message(sessions: u64, projects: u64) -> String {
    if sessions == 0 {
        return "The agent signs out of every site. No tabs on the shared agent profile are open right now.".into();
    }
    let chats = if sessions == 1 { "1 chat".to_owned() } else { format!("{sessions} chats") };
    let scope = if projects == 1 { "1 project".to_owned() } else { format!("{projects} projects") };
    format!("The agent signs out of every site and {chats} in {scope} lose their agent browser tabs.")
}

pub fn bool_at(policy: &Value, key: &str) -> bool {
    policy.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub fn strings_at(policy: &Value, key: &str) -> Vec<String> {
    policy.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

/// The preapprovals as `(action, origin)` pairs.
#[must_use]
pub fn preapprovals(policy: &Value) -> Vec<(String, String)> {
    policy
        .get("preapprovals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| Some((v.get("action")?.as_str()?.to_owned(), v.get("origin")?.as_str()?.to_owned())))
        .collect()
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
