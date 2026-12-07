//! Owner-only device management for the `troupe-server devices` CLI.
//!
//! The module has three tightly coupled pieces:
//!
//! - standalone-only loopback control routes under `/server/devices` (in the
//!   sibling `server_devices_control` module), each of which requires the
//!   host-local credential from a direct loopback peer;
//! - the CLI parser and transport selection (running server first, offline
//!   registry second);
//! - the owner-only `server-control.json` discovery file that tells the CLI
//!   which loopback port this server bound.
//!
//! There is deliberately no reset route. Reset is an offline destructive
//! operation protected by the state-directory lock and an explicit CLI
//! confirmation flag.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_protocol::ws::{DeviceAccess, DevicePublic};

use crate::data_lock::DataLocks;
use crate::web::auth::identity::HostIdentity;
use crate::web::auth::persistence;
use crate::web::auth::registry::{Access, Approval, DeviceRegistry};
use crate::web::auth::WebAuthToken;

/// Owner-only discovery file in the server state directory.
pub(crate) const CONTROL_DISCOVERY_FILE: &str = "server-control.json";
/// Exact refusal printed when an offline mutation cannot take the host lock.
pub(crate) const OFFLINE_LOCK_BUSY_MESSAGE: &str = "cannot mutate devices offline: another process holds the device registry lock; stop the other Troupe host and retry";
/// The destructive reset confirmation flag. It is long on purpose.
pub(crate) const CONFIRM_RESET_FLAG: &str = "--confirm-destroy-all-devices";

const CONTROL_TIMEOUT: Duration = Duration::from_millis(1200);

/// Parsed `devices` CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DevicesCli {
    pub state_dir: Option<PathBuf>,
    pub command: DevicesCommand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DevicesCommand {
    List { json: bool },
    Approve { device_id: String, access: Option<Access> },
    Reject { device_id: String },
    Revoke { device_id: String },
    Reset { confirmed: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DevicesCliParseError {
    Help,
    Message(String),
}

fn usage() -> &'static str {
    "USAGE:\n    troupe-server devices list [--json] [--state-dir <path>]\n    troupe-server devices approve <id> [--access view-only|full-control] [--state-dir <path>]\n    troupe-server devices reject <id> [--state-dir <path>]\n    troupe-server devices revoke <id> [--state-dir <path>]\n    troupe-server devices reset --confirm-destroy-all-devices [--state-dir <path>]"
}

fn parse_access(value: &str) -> Result<Access, DevicesCliParseError> {
    match value {
        "view-only" => Ok(Access::ViewOnly),
        "full-control" => Ok(Access::FullControl),
        _ => Err(DevicesCliParseError::Message(format!(
            "invalid --access '{value}': expected view-only or full-control"
        ))),
    }
}

pub(crate) fn parse_devices_args(args: &[String]) -> Result<DevicesCli, DevicesCliParseError> {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        return Err(DevicesCliParseError::Help);
    }
    let mut positional = Vec::new();
    let mut state_dir = None;
    let mut json = false;
    let mut access = None;
    let mut confirm_reset = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--state-dir" => {
                let value = iter.next().ok_or_else(|| {
                    DevicesCliParseError::Message("missing value for --state-dir".to_string())
                })?;
                if value.trim().is_empty() {
                    return Err(DevicesCliParseError::Message(
                        "invalid --state-dir: path cannot be empty".to_string(),
                    ));
                }
                state_dir = Some(PathBuf::from(value));
            }
            "--json" => json = true,
            "--access" => {
                let value = iter.next().ok_or_else(|| {
                    DevicesCliParseError::Message("missing value for --access".to_string())
                })?;
                access = Some(parse_access(value)?);
            }
            "--confirm-destroy-all-devices" => confirm_reset = true,
            _ if arg.starts_with('-') => {
                return Err(DevicesCliParseError::Message(format!(
                    "unknown option for 'troupe-server devices': {arg}"
                )));
            }
            _ => positional.push(arg.clone()),
        }
    }
    let Some(verb) = positional.first().map(String::as_str) else {
        return Err(DevicesCliParseError::Message(
            "missing devices subcommand (list, approve, reject, revoke, or reset)".to_string(),
        ));
    };
    let operands = &positional[1..];
    let command = match verb {
        "list" => {
            if !operands.is_empty() {
                return Err(DevicesCliParseError::Message(
                    "devices list accepts no device id".to_string(),
                ));
            }
            if access.is_some() || confirm_reset {
                return Err(DevicesCliParseError::Message(
                    "devices list accepts only --json and --state-dir".to_string(),
                ));
            }
            DevicesCommand::List { json }
        }
        "approve" => {
            if operands.len() != 1 {
                return Err(DevicesCliParseError::Message(
                    "devices approve requires exactly one device id".to_string(),
                ));
            }
            if json || confirm_reset {
                return Err(DevicesCliParseError::Message(
                    "invalid flag for devices approve".to_string(),
                ));
            }
            DevicesCommand::Approve {
                device_id: operands[0].clone(),
                access,
            }
        }
        "reject" | "revoke" => {
            if operands.len() != 1 {
                return Err(DevicesCliParseError::Message(format!(
                    "devices {verb} requires exactly one device id"
                )));
            }
            if json || access.is_some() || confirm_reset {
                return Err(DevicesCliParseError::Message(format!(
                    "invalid flag for devices {verb}"
                )));
            }
            if verb == "reject" {
                DevicesCommand::Reject {
                    device_id: operands[0].clone(),
                }
            } else {
                DevicesCommand::Revoke {
                    device_id: operands[0].clone(),
                }
            }
        }
        "reset" => {
            if !operands.is_empty() || json || access.is_some() {
                return Err(DevicesCliParseError::Message(
                    "devices reset accepts only --confirm-destroy-all-devices and --state-dir"
                        .to_string(),
                ));
            }
            DevicesCommand::Reset {
                confirmed: confirm_reset,
            }
        }
        _ => {
            return Err(DevicesCliParseError::Message(format!(
                "unknown devices subcommand '{verb}'"
            )));
        }
    };
    Ok(DevicesCli { state_dir, command })
}

fn resolve_state_dir(override_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_dir {
        return dir.to_path_buf();
    }
    crate::onboard::OnboardAnswers::defaults()
        .to_server_config()
        .service_account_state_dir()
}

/// The CLI output projection. It contains no credential hash, public key, or
/// approval code, and always includes the origin even when the wire projection
/// omits the paired default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceOutput {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub access: String,
    pub approval: String,
    pub origin: String,
    pub revoked: bool,
    pub last_seen: u64,
}

fn access_text(access: &DeviceAccess) -> &'static str {
    match access {
        DeviceAccess::ViewOnly => "view-only",
        DeviceAccess::FullControl => "full-control",
    }
}

fn output_device(device: &DevicePublic) -> DeviceOutput {
    DeviceOutput {
        id: device.id.clone(),
        name: device.name.clone(),
        platform: device.platform.clone(),
        access: access_text(&device.access).to_string(),
        approval: match device.approval {
            troupe_protocol::ws::DeviceApproval::Pending => "pending",
            troupe_protocol::ws::DeviceApproval::Approved => "approved",
            troupe_protocol::ws::DeviceApproval::Rejected => "rejected",
        }
        .to_string(),
        origin: match device.origin {
            troupe_protocol::ws::DeviceOrigin::Paired => "paired",
            troupe_protocol::ws::DeviceOrigin::LegacyEnrolled => "legacy-enrolled",
            troupe_protocol::ws::DeviceOrigin::Compat => "compat",
        }
        .to_string(),
        revoked: device.revoked,
        last_seen: device.last_seen,
    }
}

fn output_devices(devices: &[DevicePublic]) -> Vec<DeviceOutput> {
    devices.iter().map(output_device).collect()
}

pub(crate) fn format_devices_text(devices: &[DevicePublic]) -> String {
    if devices.is_empty() {
        return "no devices registered\n".to_string();
    }
    let devices = output_devices(devices);
    let mut out = String::from(
        "ID                                   NAME                     PLATFORM   ACCESS        APPROVAL   ORIGIN           REVOKED  LAST SEEN\n",
    );
    for device in devices {
        out.push_str(&format!(
            "{:<36} {:<24} {:<10} {:<13} {:<10} {:<16} {:<8} {}\n",
            device.id,
            device.name,
            device.platform,
            device.access,
            device.approval,
            device.origin,
            device.revoked,
            device.last_seen
        ));
    }
    out
}

pub(crate) fn format_devices_json(devices: &[DevicePublic]) -> Result<String, String> {
    serde_json::to_string_pretty(&output_devices(devices))
        .map(|json| format!("{json}\n"))
        .map_err(|error| format!("could not encode devices as JSON: {error}"))
}

#[derive(Debug)]
enum CommandOutcome {
    Devices(Vec<DevicePublic>),
    Approved(DevicePublic),
    Rejected(String),
    Revoked(String),
    Reset,
}

/// The owner-only discovery document. The port is not a secret, but the file
/// is owner-only so a bearer-token holder cannot use the host file API as a
/// cheap way to enumerate or steer local control clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ControlDiscovery {
    version: u32,
    port: u16,
    pid: u32,
}

fn control_discovery_path(state_dir: &Path) -> PathBuf {
    state_dir.join(CONTROL_DISCOVERY_FILE)
}

/// Write the actual bound loopback control port for same-owner CLI discovery.
/// The write is staged and renamed so a reader never sees a partial document.
pub(crate) fn write_control_discovery(state_dir: &Path, port: u16) -> Result<(), String> {
    let path = control_discovery_path(state_dir);
    let staging = state_dir.join(format!(
        "{CONTROL_DISCOVERY_FILE}.{}.tmp",
        std::process::id()
    ));
    crate::web::host_secrets::protect(&path);
    crate::web::host_secrets::protect(&staging);
    let discovery = ControlDiscovery {
        version: 1,
        port,
        pid: std::process::id(),
    };
    let contents = serde_json::to_string(&discovery)
        .map_err(|error| format!("could not encode server control discovery: {error}"))?;
    let _ = std::fs::remove_file(&staging);
    crate::web::auth::persist_owner_only_file(&staging, &format!("{contents}\n"))
        .and_then(|()| std::fs::rename(&staging, &path))
        .map_err(|error| {
            let _ = std::fs::remove_file(&staging);
            format!(
                "cannot write server control discovery to {}: {error}",
                path.display()
            )
        })
}

pub(crate) fn remove_control_discovery(state_dir: &Path) {
    let _ = std::fs::remove_file(control_discovery_path(state_dir));
}


#[cfg(unix)]
fn discovery_process_exists(pid: u32) -> bool {
    if pid > i32::MAX as u32 {
        return false;
    }
    // Signal zero probes existence/permission without delivering a signal.
    // EPERM means the pid exists for a different user, which is not this
    // owner-only server and therefore is not a usable control endpoint.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(windows)]
fn discovery_process_exists(pid: u32) -> bool {
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::processthreadsapi::OpenProcess;
    use winapi::um::winnt::PROCESS_QUERY_LIMITED_INFORMATION;

    // SAFETY: OpenProcess is a pure query handle creation call. A non-null
    // handle is owned and immediately closed; CloseHandle is never called on
    // null here.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    unsafe {
        CloseHandle(handle);
    }
    true
}

#[cfg(not(any(unix, windows)))]
fn discovery_process_exists(pid: u32) -> bool {
    pid != 0
}

fn read_control_discovery(state_dir: &Path) -> Result<Option<ControlDiscovery>, String> {
    let path = control_discovery_path(state_dir);
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "cannot inspect server control discovery at {}: {error}",
                path.display()
            ));
        }
    }
    let mut file = persistence::open_private(&path).map_err(|_| {
        format!(
            "server control discovery at {} is unsafe or unreadable",
            path.display()
        )
    })?;
    let mut contents = String::new();
    use std::io::Read as _;
    file.read_to_string(&mut contents).map_err(|error| {
        format!(
            "cannot read server control discovery at {}: {error}",
            path.display()
        )
    })?;
    let discovery: ControlDiscovery = serde_json::from_str(&contents).map_err(|_| {
        format!(
            "server control discovery at {} is corrupt",
            path.display()
        )
    })?;
    if discovery.version != 1 {
        return Err(format!(
            "server control discovery at {} has an unsupported version",
            path.display()
        ));
    }
    if discovery.pid == 0 {
        return Err(format!(
            "server control discovery at {} is corrupt",
            path.display()
        ));
    }
    if !discovery_process_exists(discovery.pid) {
        return Ok(None);
    }
    Ok(Some(discovery))
}

fn control_ports(state_dir: &Path) -> Result<Vec<u16>, String> {
    // The owner-only discovery document is the only port source. In particular
    // there is no guessing at the configured/default port: a stale guess could
    // send the host-local credential to whichever unrelated local process now
    // owns that port.
    Ok(read_control_discovery(state_dir)?
        .map(|discovery| vec![discovery.port])
        .unwrap_or_default())
}

pub(crate) use crate::server_devices_control::{
    control_devices_approve, control_devices_list, control_devices_reject, control_devices_revoke,
    HOST_LOCAL_REQUIRED_CODE,
};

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
    let Ok(client_nonce) = proof::nonce() else { return ControlAttempt::InvalidProof; };
    let response = match client.get(format!("http://127.0.0.1:{port}/server/devices"))
        .header(proof::CLIENT_NONCE, &client_nonce).send().await {
        Ok(response) => response,
        Err(_) => return ControlAttempt::Unavailable,
    };
    let Ok(challenge) = response.json::<Value>().await else { return ControlAttempt::InvalidProof; };
    let server = challenge.get("serverNonce").and_then(Value::as_str).unwrap_or_default();
    let server_mac = challenge.get("serverProof").and_then(Value::as_str).unwrap_or_default();
    if !proof::valid_nonce(server) || !proof::verify(credential.as_str(), "troupe-control-server", &client_nonce, server, server_mac) {
        return ControlAttempt::InvalidProof;
    }
    let client_mac = proof::proof(credential.as_str(), "troupe-control-client", server, &client_nonce);
    let url = format!("http://127.0.0.1:{port}{path}");
    let mut request = client.request(method, url)
        .header(proof::CLIENT_NONCE, &client_nonce)
        .header(proof::SERVER_NONCE, server)
        .header(proof::CLIENT_PROOF, client_mac);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(_) => return ControlAttempt::Unavailable,
    };
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(_) => return ControlAttempt::Unavailable,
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

async fn running_command(
    state_dir: &Path,
    command: &DevicesCommand,
) -> Result<Option<CommandOutcome>, String> {
    let ports = control_ports(state_dir)?;
    let Ok(credential) = crate::web::host_local::read(state_dir) else {
        return Ok(None);
    };
    let Ok(client) = reqwest::Client::builder()
        .connect_timeout(CONTROL_TIMEOUT)
        .timeout(CONTROL_TIMEOUT)
        // This credential must never leave the host through a configured HTTP
        // proxy, and a stale/malicious listener must not be able to redirect
        // the custom host-local header to another address.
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
            ControlAttempt::InvalidProof => return Err("running server failed host-local authentication".into()),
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

fn registry_error(action: &str, error: persistence::Error) -> String {
    match error {
        persistence::Error::Io(source) => format!("could not {action}: {source}"),
        persistence::Error::Corrupt => format!("could not {action}: remote device state is corrupt"),
        persistence::Error::UnknownVersion => {
            format!("could not {action}: remote device state has an unsupported version")
        }
        persistence::Error::UnsafePath => {
            format!("could not {action}: remote device state path is unsafe")
        }
        persistence::Error::Crypto => format!("could not {action}: remote identity crypto failed"),
        persistence::Error::MissingDevice => {
            crate::web::auth::devices::DEVICE_NOT_FOUND_MESSAGE.to_string()
        }
    }
}

fn offline_registry_list(state_dir: &Path) -> Result<Vec<DevicePublic>, String> {
    match DeviceRegistry::load_existing(state_dir) {
        Ok(registry) => Ok(registry
            .devices
            .iter()
            .map(crate::web::auth::devices::public_device)
            .collect()),
        Err(persistence::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(Vec::new())
        }
        Err(error) => Err(registry_error("read the device registry", error)),
    }
}

fn offline_lock(state_dir: &Path) -> Result<DataLocks, String> {
    let mut locks = DataLocks::new();
    for dir in [state_dir.to_path_buf(), state_dir.join("remote")] {
        locks.lock_dir(&dir).map_err(|error| {
            if error.is_busy() {
                OFFLINE_LOCK_BUSY_MESSAGE.to_string()
            } else {
                format!("could not lock the device registry directory: {error}")
            }
        })?;
    }
    Ok(locks)
}

fn find_device(registry: &DeviceRegistry, device_id: &str) -> Result<crate::web::auth::registry::Device, String> {
    registry
        .devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .ok_or_else(|| crate::web::auth::devices::DEVICE_NOT_FOUND_MESSAGE.to_string())
}

fn ensure_mutable_pending(device: &crate::web::auth::registry::Device) -> Result<(), String> {
    if device.revoked {
        return Err(crate::web::auth::principal::DEVICE_REVOKED_MESSAGE.to_string());
    }
    if !matches!(device.approval, Approval::Pending) {
        return Err(crate::web::auth::devices::DEVICE_NOT_PENDING_MESSAGE.to_string());
    }
    Ok(())
}

fn offline_mutate(state_dir: &Path, command: &DevicesCommand) -> Result<CommandOutcome, String> {
    let _locks = offline_lock(state_dir)?;
    match command {
        DevicesCommand::Approve { device_id, access } => {
            let mut registry = DeviceRegistry::load(state_dir)
                .map_err(|error| registry_error("load the device registry", error))?;
            let current = find_device(&registry, device_id)?;
            ensure_mutable_pending(&current)?;
            let access = access.clone().unwrap_or(current.access);
            registry
                .approve(state_dir, device_id, access)
                .map_err(|error| registry_error("approve the device", error))?;
            let device = find_device(&registry, device_id)?;
            Ok(CommandOutcome::Approved(
                crate::web::auth::devices::public_device(&device),
            ))
        }
        DevicesCommand::Reject { device_id } => {
            let mut registry = DeviceRegistry::load(state_dir)
                .map_err(|error| registry_error("load the device registry", error))?;
            let current = find_device(&registry, device_id)?;
            if current.revoked {
                return Err(crate::web::auth::principal::DEVICE_REVOKED_MESSAGE.to_string());
            }
            if matches!(current.approval, Approval::Approved) {
                return Err(crate::web::auth::devices::DEVICE_NOT_PENDING_MESSAGE.to_string());
            }
            if !matches!(current.approval, Approval::Rejected) {
                registry
                    .reject(state_dir, device_id)
                    .map_err(|error| registry_error("reject the device", error))?;
            }
            Ok(CommandOutcome::Rejected(device_id.clone()))
        }
        DevicesCommand::Revoke { device_id } => {
            let mut registry = DeviceRegistry::load(state_dir)
                .map_err(|error| registry_error("load the device registry", error))?;
            find_device(&registry, device_id)?;
            registry
                .revoke(state_dir, device_id)
                .map_err(|error| registry_error("revoke the device", error))?;
            Ok(CommandOutcome::Revoked(device_id.clone()))
        }
        DevicesCommand::Reset { .. } => {
            HostIdentity::reset(state_dir)
                .map_err(|error| registry_error("reset the remote host identity", error))?;
            Ok(CommandOutcome::Reset)
        }
        DevicesCommand::List { .. } => unreachable!("offline list does not take the mutation lock"),
    }
}

async fn execute(parsed: &DevicesCli) -> Result<CommandOutcome, String> {
    let state_dir = resolve_state_dir(parsed.state_dir.as_deref());
    if matches!(parsed.command, DevicesCommand::Reset { confirmed: false }) {
        return Err(format!(
            "refusing to destroy all devices without {CONFIRM_RESET_FLAG}"
        ));
    }
    if let Some(outcome) = running_command(&state_dir, &parsed.command).await? {
        return Ok(outcome);
    }
    match &parsed.command {
        DevicesCommand::List { .. } => offline_registry_list(&state_dir).map(CommandOutcome::Devices),
        _ => offline_mutate(&state_dir, &parsed.command),
    }
}

fn print_outcome(outcome: CommandOutcome, json: bool, out: &mut dyn Write) -> Result<(), String> {
    match outcome {
        CommandOutcome::Devices(devices) => {
            let text = if json {
                format_devices_json(&devices)?
            } else {
                format_devices_text(&devices)
            };
            write!(out, "{text}").map_err(|error| format!("could not write output: {error}"))?;
        }
        CommandOutcome::Approved(device) => {
            writeln!(
                out,
                "approved device {} ({})",
                device.id,
                access_text(&device.access)
            )
            .map_err(|error| format!("could not write output: {error}"))?;
        }
        CommandOutcome::Rejected(device_id) => {
            writeln!(out, "rejected device {device_id}")
                .map_err(|error| format!("could not write output: {error}"))?;
        }
        CommandOutcome::Revoked(device_id) => {
            writeln!(out, "revoked device {device_id}")
                .map_err(|error| format!("could not write output: {error}"))?;
        }
        CommandOutcome::Reset => {
            writeln!(out, "reset all devices; host identity generation advanced")
                .map_err(|error| format!("could not write output: {error}"))?;
        }
    }
    Ok(())
}

pub(crate) fn run_with_io(
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let parsed = match parse_devices_args(args) {
        Ok(parsed) => parsed,
        Err(DevicesCliParseError::Help) => {
            let _ = writeln!(out, "{}", usage());
            return ExitCode::SUCCESS;
        }
        Err(DevicesCliParseError::Message(message)) => {
            let _ = writeln!(err, "{message}\n{}", usage());
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = writeln!(err, "could not start device control runtime: {error}");
            return ExitCode::from(1);
        }
    };
    match runtime.block_on(execute(&parsed)) {
        Ok(outcome) => {
            let json = matches!(parsed.command, DevicesCommand::List { json: true });
            match print_outcome(outcome, json, out) {
                Ok(()) => ExitCode::SUCCESS,
                Err(message) => {
                    let _ = writeln!(err, "{message}");
                    ExitCode::from(1)
                }
            }
        }
        Err(message) if message.starts_with("refusing to destroy all devices without") => {
            let _ = writeln!(err, "{message}");
            ExitCode::from(2)
        }
        Err(message) => {
            let _ = writeln!(err, "{message}");
            ExitCode::from(1)
        }
    }
}

/// CLI entry point used by `server_main`.
pub fn run(args: &[String]) -> ExitCode {
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    run_with_io(args, &mut out, &mut err)
}

#[cfg(test)]
#[path = "server_devices_tests.rs"]
mod tests;
