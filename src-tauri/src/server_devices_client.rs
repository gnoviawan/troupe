//! Authenticated loopback transport for device CLI commands.
use std::path::Path;
use std::time::Duration;
use serde::Deserialize;
use serde_json::Value;
use troupe_protocol::ws::DevicePublic;
use crate::web::auth::WebAuthToken;
use crate::web::auth::registry::Access;
use super::{CommandOutcome, DevicesCommand, HOST_LOCAL_REQUIRED_CODE};
use super::discovery::control_ports;
const CHALLENGE_TIMEOUT: Duration = Duration::from_millis(1200);
// Exceeds the server's 2 s revoke teardown acknowledgement window so live
// revocations do not time out mid-teardown.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const COMMAND_TIMEOUT_MESSAGE: &str =
    "server did not answer in time; the change may have been applied — run `troupe-server devices list`";

#[derive(Debug, Deserialize)]
struct ControlReply {
    success: bool,
    #[serde(default)]
    data: Option<Value>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

enum ControlAttempt {
    Unavailable,
    InvalidProof,
    TimedOut,
    Reply(ControlReply),
}

async fn control_call(
    client: &reqwest::Client,
    port: u16,
    credential: &WebAuthToken,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> ControlAttempt {
    use crate::server_devices_proof as proof;
    let Ok(client_nonce) = proof::nonce() else {
        return ControlAttempt::InvalidProof;
    };
    let response = match client
        .get(format!("http://127.0.0.1:{port}/server/devices"))
        .timeout(CHALLENGE_TIMEOUT)
        .header(proof::CLIENT_NONCE, &client_nonce)
        .send()
        .await
    {
        Ok(response) => response,
        Err(_) => return ControlAttempt::Unavailable,
    };
    let Ok(challenge) = response.json::<Value>().await else {
        return ControlAttempt::InvalidProof;
    };
    let server = challenge
        .get("serverNonce")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let server_mac = challenge
        .get("serverProof")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !proof::valid_nonce(server)
        || !proof::verify(
            credential.as_str(),
            "troupe-control-server",
            &client_nonce,
            server,
            server_mac,
        )
    {
        return ControlAttempt::InvalidProof;
    }
    let client_mac = proof::proof(
        credential.as_str(),
        "troupe-control-client",
        server,
        &client_nonce,
    );
    let url = format!("http://127.0.0.1:{port}{path}");
    let mut request = client
        .request(method, url)
        .timeout(COMMAND_TIMEOUT)
        .header(proof::CLIENT_NONCE, &client_nonce)
        .header(proof::SERVER_NONCE, server)
        .header(proof::CLIENT_PROOF, client_mac);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let bytes = match tokio::time::timeout(COMMAND_TIMEOUT, async {
        let response = request.send().await?;
        response.bytes().await
    })
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) if !error.is_timeout() => return ControlAttempt::Unavailable,
        Ok(Err(_)) | Err(_) => return ControlAttempt::TimedOut,
    };
    match serde_json::from_slice::<ControlReply>(&bytes) {
        Ok(reply)
            if matches!(
                reply.code.as_deref(),
                Some(HOST_LOCAL_REQUIRED_CODE) | Some("UNAUTHORIZED")
            ) =>
        {
            // A host-local refusal (or an older server's outer bearer-gate
            // refusal) is not a device-management answer. Keep probing, then
            // use the locked offline path rather than mistaking transport
            // admission for a registry refusal.
            ControlAttempt::Unavailable
        }
        Ok(reply) => ControlAttempt::Reply(reply),
        Err(_) => ControlAttempt::Unavailable,
    }
}

fn control_error(reply: ControlReply) -> String {
    reply
        .error
        .unwrap_or_else(|| "the running server refused the device operation".to_string())
}

pub(super) async fn running_command(
    state_dir: &Path,
    command: &DevicesCommand,
) -> Result<Option<CommandOutcome>, String> {
    let ports = control_ports(state_dir)?;
    let Ok(credential) = crate::web::host_local::read(state_dir) else {
        return Ok(None);
    };
    let Ok(client) = reqwest::Client::builder()
        .connect_timeout(CHALLENGE_TIMEOUT)
        .timeout(COMMAND_TIMEOUT)
        // Control requests must never leave the host through a configured HTTP
        // proxy, and a stale/malicious listener must not be able to redirect
        // control proof headers to another address.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return Ok(None);
    };
    for port in ports {
        let (method, path, body) = match command {
            DevicesCommand::List { .. } => (
                reqwest::Method::GET,
                "/server/devices",
                None,
            ),
            DevicesCommand::Approve { device_id, access } => (
                reqwest::Method::POST,
                "/server/devices/approve",
                Some(serde_json::json!({
                    "deviceId": device_id,
                    "access": access.as_ref().map(|access| match access {
                        Access::ViewOnly => "view-only",
                        Access::FullControl => "full-control",
                    }),
                })),
            ),
            DevicesCommand::Reject { device_id } => (
                reqwest::Method::POST,
                "/server/devices/reject",
                Some(serde_json::json!({ "deviceId": device_id })),
            ),
            DevicesCommand::Revoke { device_id } => (
                reqwest::Method::POST,
                "/server/devices/revoke",
                Some(serde_json::json!({ "deviceId": device_id })),
            ),
            DevicesCommand::Reset { .. } => return Ok(None),
        };
        match control_call(&client, port, &credential, method, path, body).await {
            ControlAttempt::Unavailable => continue,
            ControlAttempt::InvalidProof => {
                return Err("running server failed host-local authentication".into());
            }
            ControlAttempt::TimedOut => return Err(COMMAND_TIMEOUT_MESSAGE.into()),
            ControlAttempt::Reply(reply) if !reply.success => {
                return Err(control_error(reply));
            }
            ControlAttempt::Reply(reply) => {
                let data = reply.data.unwrap_or(Value::Null);
                return match command {
                    DevicesCommand::List { .. } => serde_json::from_value::<Vec<DevicePublic>>(data)
                        .map(|devices| Some(CommandOutcome::Devices(devices)))
                        .map_err(|_| "the running server returned malformed devices".to_string()),
                    DevicesCommand::Approve { .. } => serde_json::from_value::<DevicePublic>(data)
                        .map(|device| Some(CommandOutcome::Approved(device)))
                        .map_err(|_| "the running server returned a malformed approved device".to_string()),
                    DevicesCommand::Reject { device_id } => {
                        Ok(Some(CommandOutcome::Rejected(device_id.clone())))
                    }
                    DevicesCommand::Revoke { device_id } => {
                        Ok(Some(CommandOutcome::Revoked(device_id.clone())))
                    }
                    DevicesCommand::Reset { .. } => Ok(None),
                };
            }
        }
    }
    Ok(None)
}

