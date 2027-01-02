//! Classifies the errors of OpenCode.
//!
//! A failed prompt gets the host's verdict in its `data` and loses the
//! `Internal error:` prefix. The driver reads the verdict from there
//! (`manager::opencode_errors`).

use serde_json::{Value, json};

use super::{Asked, Ctx, Out, Stage, object, text};
use crate::acp::events::AcpErrorDetail;
use crate::acp::opencode_turn::{Failure, FailureKind, VERDICT};
use crate::acp::provider_errors::{ProviderErrorKind, classify_provider_error};

const AUTH_REQUIRED: i64 = -32000;
const QUOTA_EXCEEDED: i64 = -32003;
const INTERNAL: i64 = -32603;
const PREFIX: &str = "Internal error: ";
/// A reset further off than this is no real one.
const MAX_WAIT_MS: u64 = 366 * 24 * 60 * 60 * 1000;
const MAX_NAME: usize = 64;

/// OpenCode's own words say only "provider authentication required".
const SIGN_IN: &str =
    "The model provider refused access. Sign in again or connect another provider.";

/// `errorName`s of limits. Only `provider.quota` comes as `-32003`.
const LIMITS: [&str; 9] = [
    "provider.quota",
    "provider.rate-limit",
    "provider.free-limit",
    "provider.go-limit",
    "provider.go-active",
    "provider.budget-limit",
    "provider.model-budget-limit",
    "provider.chatgpt-limit",
    "provider.chatgpt-workspace-limit",
];
const REJECTED: [&str; 2] = ["provider.invalid-request", "provider.unsupported-operation"];

#[derive(Default)]
pub(super) struct Errors;

impl Stage for Errors {
    fn replied(
        &mut self,
        _ctx: &mut Ctx,
        _out: &mut Out,
        asked: &Asked,
        mut frame: Value,
    ) -> Option<Value> {
        if asked.method == "session/prompt" {
            if let Some(error) = frame.get_mut("error") {
                judge(error, crate::acp::session_persistence::now_millis());
            }
        }
        Some(frame)
    }
}

/// What the code, `data.service` and `data.errorName` say. `None` leaves it
/// to the wording.
fn kind_of(code: i64, service: Option<&str>, name: Option<&str>) -> Option<FailureKind> {
    match (code, service, name) {
        (AUTH_REQUIRED, ..) | (_, _, Some("provider.auth")) => Some(FailureKind::SignIn),
        (QUOTA_EXCEEDED, ..) => Some(FailureKind::Limit),
        (_, Some("command"), _) | (_, _, Some("CommandExecutionError")) => {
            Some(FailureKind::Command)
        }
        (_, _, Some(name)) if LIMITS.contains(&name) => Some(FailureKind::Limit),
        (_, _, Some(name)) if REJECTED.contains(&name) => Some(FailureKind::Rejected),
        (_, _, Some(name)) if name.starts_with("provider.") && name != "provider.unknown" => {
            Some(FailureKind::Failed)
        }
        _ => None,
    }
}

/// The verdict of the general classifier, for errors OpenCode does not name.
fn kind_by_wording(code: i64, error: &Value) -> FailureKind {
    let detail = AcpErrorDetail {
        message: error["message"].as_str().unwrap_or_default().to_string(),
        code: i32::try_from(code).ok(),
        data: error.get("data").cloned(),
        rpc_message_len: None,
        timed_out: false,
        connection_closed: false,
        in_circles: None,
    };
    match classify_provider_error(&detail) {
        Some(ProviderErrorKind::QuotaExceeded | ProviderErrorKind::SessionLimit) => {
            FailureKind::Limit
        }
        Some(ProviderErrorKind::RequestRejected) => FailureKind::Rejected,
        // Circles are the crew's own finding, never an error of OpenCode.
        Some(ProviderErrorKind::WentInCircles) | None => FailureKind::Failed,
    }
}

/// A name fit for the log and the record.
fn clean_name(name: &str) -> Option<String> {
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    (plain && name.len() <= MAX_NAME).then(|| name.to_string())
}

/// Rewrite one prompt error. Other codes, such as a missing session, pass.
fn judge(error: &mut Value, now: u64) {
    let Some(code) = error.get("code").and_then(Value::as_i64) else {
        return;
    };
    if !matches!(code, AUTH_REQUIRED | QUOTA_EXCEEDED | INTERNAL) {
        return;
    }
    let data = error.get("data").cloned().unwrap_or(Value::Null);
    let name = text(&data, "errorName");
    let kind =
        kind_of(code, text(&data, "service"), name).unwrap_or_else(|| kind_by_wording(code, error));
    let wait = data
        .get("retryAfterMs")
        .and_then(Value::as_f64)
        .filter(|ms| *ms > 0.0 && *ms <= MAX_WAIT_MS as f64)
        .map(|ms| ms.ceil() as u64);
    let failure = Failure {
        kind,
        name: name.and_then(clean_name),
        status: data
            .get("status")
            .and_then(Value::as_u64)
            .and_then(|status| u16::try_from(status).ok()),
        resets_at: wait
            .filter(|_| kind == FailureKind::Limit)
            .map(|ms| now.saturating_add(ms)),
    };
    log::info!(
        "[acp-opencode] prompt failed: {kind:?} ({}, status {:?}, reset known: {})",
        failure.name.as_deref().unwrap_or("unnamed"),
        failure.status,
        failure.resets_at.is_some()
    );
    let message = error["message"].as_str().unwrap_or_default();
    let plain = message.strip_prefix(PREFIX).unwrap_or(message).trim();
    let message = match kind {
        FailureKind::SignIn => SIGN_IN,
        FailureKind::Command if plain.is_empty() => "OpenCode could not run this command.",
        _ if plain.is_empty() => "OpenCode could not finish this turn.",
        _ => plain,
    };
    error["message"] = json!(message);
    object(error, "data").insert(VERDICT.into(), json!(failure));
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
