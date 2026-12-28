//! The HTTP side of the "can approve" device setting: the marker the auth
//! gate puts on a request, and what the marked request may not do.

use axum::http::request::Parts;
use serde_json::Value;

use super::devices::{APPROVE_NOT_ALLOWED_CODE, APPROVE_NOT_ALLOWED_MESSAGE};
use crate::web::fs_api::IpcBody;

/// Request extension the auth gate adds when the request's signed device may
/// not approve. Requests of the host itself never carry it.
#[derive(Debug, Clone, Copy)]
pub struct ApprovingOff;

/// Whether the device behind this request may not approve.
#[must_use]
pub fn approving_off(parts: &Parts) -> bool {
    parts.extensions.get::<ApprovingOff>().is_some()
}

/// The `APPROVE_NOT_ALLOWED` body.
pub(crate) fn approving_off_body<T>() -> IpcBody<T> {
    IpcBody::err(APPROVE_NOT_ALLOWED_MESSAGE, APPROVE_NOT_ALLOWED_CODE)
}

/// Whether a browser or Computer Use policy operation lets agents act with
/// fewer questions: a longer allowed or pre-approved list, a question turned
/// off, or Computer Use turned on with the lists it already has.
#[must_use]
pub fn policy_op_asks_less(op: &Value) -> bool {
    let enabled = op["enabled"].as_bool();
    match op["op"].as_str().unwrap_or_default() {
        "add_origin" | "add_preapproval" | "add_app" => true,
        "set_enabled" => enabled == Some(true),
        name => name.starts_with("set_ask_before_") && enabled == Some(false),
    }
}

#[cfg(test)]
#[path = "approving_off_tests.rs"]
mod tests;
