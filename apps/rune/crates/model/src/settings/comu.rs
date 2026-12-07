//! The Computer Use settings pages' types and words (`ComuPolicySettings.tsx`,
//! `comu-policy-api.ts`, `shared/types/comu.types.ts`).

use serde::Deserialize;

use super::policy::Failure;

/// `ComuPolicyReason`.
pub const KNOWN_REASONS: [&str; 10] = [
    "invalid_app_id",
    "limit_exceeded",
    "malformed_operation",
    "invalid_project_id",
    "app_scope_required",
    "project_scope_mismatch",
    "revision_conflict",
    "policy_read_only",
    "policy_store_unavailable",
    "storage_failed",
];

/// `describeComuFailure(comuPolicyFailure(result))`.
#[must_use]
pub fn describe(failure: &Failure) -> String {
    let message = failure.message(&KNOWN_REASONS);
    match failure.reason(&KNOWN_REASONS) {
        Some("policy_store_unavailable") => "Computer Use rules aren't available on this host.".into(),
        Some("invalid_app_id") => message.into(),
        Some("limit_exceeded") => "Too many apps are already in this allow-list.".into(),
        Some("policy_read_only") => "These rules were saved by a newer version of Troupe and cannot be edited here.".into(),
        _ if message.is_empty() => "Could not update Computer Use rules.".into(),
        _ => message.into(),
    }
}

/// The reason of a failure, for logs (never the message).
#[must_use]
pub fn reason(failure: &Failure) -> String {
    failure.reason(&KNOWN_REASONS).unwrap_or("none").into()
}

/// `AppComuPolicy`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppPolicy {
    pub revision: u64,
    pub read_only: bool,
    pub enabled: bool,
    pub cursor_enabled: bool,
    pub screen_indicator_enabled: bool,
    pub ask_before_driving_apps: bool,
    pub ask_before_foreground_desktop: bool,
    pub ask_before_clipboard_read: bool,
    pub allowed_apps: Vec<String>,
}

/// `ProjectComuPolicy`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectPolicy {
    pub revision: u64,
    pub read_only: bool,
    pub allowed_apps: Vec<String>,
}

/// `ComuOsPermissionsStatus`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Permissions {
    pub platform: String,
    pub ready: bool,
    pub accessibility_granted: bool,
    pub screen_recording_granted: bool,
    pub summary: String,
}

/// The System permissions row's label: `osPerms ? ready ? .. : .. : unavailable`.
#[must_use]
pub fn permissions_label(status: Option<&Permissions>) -> &'static str {
    match status {
        Some(p) if p.ready => "System access ready",
        Some(_) => "System access needed",
        None => "System access status unavailable",
    }
}

/// The System permissions row's description.
#[must_use]
pub fn permissions_description(status: Option<&Permissions>, error: Option<&Failure>) -> String {
    match (status, error) {
        (Some(p), _) => p.summary.clone(),
        (None, Some(f)) => describe(f),
        (None, None) => "Checking system permissions…".into(),
    }
}

#[cfg(test)]
#[path = "comu_tests.rs"]
mod tests;
