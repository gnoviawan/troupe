//! Remote access `/ws` requests (`web::listeners_api`) for the host-local
//! desktop client: `listeners_status`, `listeners_set_lan {enabled, port?}`,
//! `listeners_set_tunnel {enabled}` and `listeners_rotate_token`. Each
//! answers the listeners' status, whose URLs carry the remote token, so
//! nothing here logs a reply.

use super::*;
use crate::remote::TunnelMode;
use crate::web::listeners_api::{ListenersStatus, RemoteStartError};

/// Every remote access request type.
pub const LISTENERS_WS_REQUESTS: &[&str] = &[
    "listeners_status",
    "listeners_set_lan",
    "listeners_set_tunnel",
    "listeners_rotate_token",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Toggle {
    enabled: bool,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    tunnel_mode: Option<TunnelMode>,
}

fn status_reply(id: String, status: Result<ListenersStatus, RemoteStartError>) -> WsReply {
    match status.and_then(|status| {
        serde_json::to_value(status).map_err(|e| RemoteStartError::Operation(e.to_string()))
    }) {
        Ok(value) => WsReply::ok(id, Some(value)),
        Err(error) => {
            let code = error.code().to_string();
            WsReply::err_with_code(id, code, error.into_message())
        }
    }
}

/// Run one remote access request.
pub(super) async fn handle_listeners_request(
    id: String,
    request_type: &str,
    payload: &Value,
    env: &HandlerEnv,
) -> WsReply {
    let Some(listeners) = env.relay.listeners() else {
        return WsReply::err(
            id,
            WsErrorCode::Unsupported,
            "this host has no remote access controls",
        );
    };
    let toggle = || {
        serde_json::from_value::<Toggle>(payload.clone())
            .map_err(|_| format!("malformed {request_type} payload (want enabled, port?, tunnelMode?)"))
    };
    let status = match request_type {
        "listeners_status" => Ok(listeners.status().await),
        "listeners_set_lan" => match toggle() {
            Ok(Toggle {
                enabled: true,
                port,
                ..
            }) => listeners.start_lan(port).await,
            Ok(Toggle { enabled: false, .. }) => Ok(listeners.stop_lan().await),
            Err(message) => Err(RemoteStartError::Operation(message)),
        },
        "listeners_set_tunnel" => match toggle() {
            Ok(Toggle {
                enabled: true,
                tunnel_mode,
                ..
            }) => listeners.start_tunnel(tunnel_mode).await,
            Ok(Toggle { enabled: false, .. }) => Ok(listeners.stop_tunnel().await),
            Err(message) => Err(RemoteStartError::Operation(message)),
        },
        "listeners_rotate_token" => listeners.rotate_token().await,
        other => Err(RemoteStartError::Operation(format!(
            "unknown remote access request `{other}`"
        ))),
    };
    if let Err(message) = &status {
        warn!(
            target: "termul::web::ws",
            request = request_type,
            "remote access request failed: {message}"
        );
    }
    status_reply(id, status)
}
