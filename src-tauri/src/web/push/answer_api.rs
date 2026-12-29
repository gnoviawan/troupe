//! Unauthenticated push-action endpoint. The single-use signed token in the
//! notification payload is the credential; it is never logged.

use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

use crate::web::auth::devices::{
    APPROVE_NOT_ALLOWED_CODE, APPROVE_NOT_ALLOWED_MESSAGE, DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
    DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
};
use crate::web::auth::principal::{DEVICE_REVOKED_CODE, DEVICE_REVOKED_MESSAGE};
use crate::web::capabilities::{write_decision, WriteFlags};
use crate::web::host_policy::{self, RemotePolicy};
use crate::web::permissions::RespondError;
use crate::web::push::answer_token::TokenError;
use crate::web::sink::ClientId;
use crate::web::ws::AppState;

const MAX_BODY_BYTES: usize = 8 * 1024;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnswerRequest {
    answer_token: String,
    action: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnswerResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    answered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    already_answered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl AnswerResponse {
    fn success(answered: bool, already_answered: Option<bool>) -> Self {
        Self {
            success: true,
            answered: Some(answered),
            already_answered,
            code: None,
            error: None,
        }
    }

    fn failure(code: &str, message: &str) -> Self {
        Self {
            success: false,
            answered: None,
            already_answered: None,
            code: Some(code.to_string()),
            error: Some(message.to_string()),
        }
    }
}

fn reply(status: StatusCode, body: AnswerResponse) -> Response {
    (status, Json(body)).into_response()
}

fn failure(status: StatusCode, code: &str, message: &str) -> Response {
    reply(status, AnswerResponse::failure(code, message))
}

/// Administrator policy is the one ceiling the owner cannot raise with the
/// per-device approve capability: a remote approval is still a remote write.
pub(crate) fn policy_refusal(policy: RemotePolicy) -> Option<(&'static str, &'static str)> {
    if policy.is_off() {
        Some((host_policy::REMOTE_POLICY_OFF_CODE, host_policy::ADMIN_OFF_MESSAGE))
    } else if policy.forces_view_only() {
        Some((
            crate::web::auth::devices::REMOTE_POLICY_VIEW_ONLY_CODE,
            host_policy::ADMIN_VIEW_ONLY_MESSAGE,
        ))
    } else {
        None
    }
}

/// `POST /api/push/answer` — answer the permission a push action names. The
/// endpoint is outside the bearer gate by design: the HMAC-signed, expiring,
/// single-use token is the credential, and every live registry check runs
/// again before the ticket is touched.
pub(crate) async fn answer(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Body,
) -> Response {
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return failure(
                StatusCode::BAD_REQUEST,
                "PUSH_ANSWER_INVALID_REQUEST",
                "invalid push answer request",
            );
        }
    };
    let request = match serde_json::from_slice::<AnswerRequest>(&bytes) {
        Ok(request) if !request.answer_token.is_empty() => request,
        _ => {
            return failure(
                StatusCode::BAD_REQUEST,
                "PUSH_ANSWER_INVALID_REQUEST",
                "invalid push answer request",
            );
        }
    };
    if !matches!(request.action.as_str(), "approve" | "reject") {
        return failure(
            StatusCode::BAD_REQUEST,
            "PUSH_ANSWER_INVALID_ACTION",
            "action must be approve or reject",
        );
    }
    let Some(auth) = state.connections.remote_auth() else {
        return failure(
            StatusCode::SERVICE_UNAVAILABLE,
            DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            DEVICE_MANAGEMENT_UNAVAILABLE_MESSAGE,
        );
    };
    let now = super::events::now();
    let claims = match auth.push_answers.verify_at(&request.answer_token, now) {
        Ok(claims) => claims,
        Err(error) => {
            let status = match error {
                TokenError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                _ => StatusCode::UNAUTHORIZED,
            };
            return failure(status, error.code(), "push answer token is not valid");
        }
    };
    if claims.host_id != auth.host().id {
        return failure(
            StatusCode::UNAUTHORIZED,
            TokenError::Invalid.code(),
            "push answer token is not valid",
        );
    }
    let Some(device) = auth.device(&claims.device_id) else {
        return failure(
            StatusCode::FORBIDDEN,
            DEVICE_REVOKED_CODE,
            DEVICE_REVOKED_MESSAGE,
        );
    };
    if device.revoked {
        return failure(
            StatusCode::FORBIDDEN,
            DEVICE_REVOKED_CODE,
            DEVICE_REVOKED_MESSAGE,
        );
    }
    if !device.may_approve() {
        return failure(
            StatusCode::FORBIDDEN,
            APPROVE_NOT_ALLOWED_CODE,
            APPROVE_NOT_ALLOWED_MESSAGE,
        );
    }
    if let Some((code, message)) = policy_refusal(host_policy::current()) {
        return failure(StatusCode::FORBIDDEN, code, message);
    }
    // The bearer gate does not run here, so the host-wide write switch the
    // socket path obeys ("Allow full control") is checked explicitly.
    let writes = WriteFlags {
        allow_remote_writes: state.allow_remote_writes,
        shared_live_writes_denied: state.shared_live_writes_denied,
    };
    if !write_decision(peer, writes).is_allowed() {
        return failure(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "this host does not allow remote devices to make changes",
        );
    }
    let approve = request.action == "approve";
    // Asked again here, because a token may be older than this rule.
    let needs_screen = crate::crew::installed()
        .is_some_and(|store| store.requests.needs_screen(&claims.request_id));
    if approve && (needs_screen || claims.allow_option_id.is_none()) {
        return failure(
            StatusCode::BAD_REQUEST,
            "PUSH_ANSWER_INVALID_ACTION",
            "this notification can only reject",
        );
    }
    let Some(rendezvous) = state.relay.rendezvous() else {
        return failure(
            StatusCode::SERVICE_UNAVAILABLE,
            DEVICE_MANAGEMENT_UNAVAILABLE_CODE,
            "permission rendezvous is not attached",
        );
    };
    // Waiting behind another permission of its chat: not answerable yet, so
    // the token stays usable for when its turn comes.
    if rendezvous.is_queued(&claims.request_id) {
        return failure(
            StatusCode::NOT_FOUND,
            "stale",
            "another permission of this chat must be answered first",
        );
    }
    if let Err(error) = auth
        .push_answers
        .consume(&request.answer_token, claims.expires_at, now)
    {
        let status = match error {
            TokenError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::UNAUTHORIZED,
        };
        return failure(status, error.code(), "push answer token is not valid");
    }

    let option_id = if approve {
        claims.allow_option_id.clone()
    } else {
        claims.reject_option_id.clone()
    };
    let answered_by = format!(
        "{} (push)",
        super::payload::sanitize_title(&device.name).unwrap_or_else(|| "device".to_string())
    );
    match rendezvous
        .try_respond_as(
            ClientId::new(),
            &claims.request_id,
            option_id.as_deref(),
            Some(answered_by.clone()),
        )
        .await
    {
        Ok((agent_id, session_id)) => {
            if let Some(store) = crate::crew::installed() {
                let recorded = Some((device.id.clone(), Some(device.name.clone())));
                if store
                    .requests
                    .answer(&claims.request_id, option_id.clone(), recorded, None)
                    .is_err()
                {
                    tracing::warn!(
                        target: "termul::web::push",
                        "crew approval attribution could not be saved"
                    );
                }
            }
            state.relay.notify_permission_resolved(
                &agent_id,
                &session_id,
                &claims.request_id,
                Some(answered_by),
            );
            state.relay.refresh_pending_chat_activity();
            tracing::info!(
                target: "termul::web::push",
                action = %request.action,
                "permission answered from a push action"
            );
            reply(StatusCode::OK, AnswerResponse::success(true, None))
        }
        Err(RespondError::AlreadyResolved | RespondError::Duplicate) => reply(
            StatusCode::CONFLICT,
            AnswerResponse::success(false, Some(true)),
        ),
        Err(RespondError::NotFound) => failure(
            StatusCode::NOT_FOUND,
            "stale",
            "no outstanding permission for this request",
        ),
        Err(RespondError::InvalidOption) => failure(
            StatusCode::BAD_REQUEST,
            "permission_denied",
            "the token's option is not among the original permission options",
        ),
        // It came to need its card since the token was looked at.
        Err(RespondError::Unseen(_)) => failure(
            StatusCode::BAD_REQUEST,
            "PUSH_ANSWER_INVALID_ACTION",
            "this notification can only reject",
        ),
    }
}
