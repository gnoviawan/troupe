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

use serde::Serialize;
use troupe_protocol::ws::{DeviceAccess, DevicePublic};

use crate::data_lock::DataLocks;
use crate::web::auth::identity::HostIdentity;
use crate::web::auth::persistence;
use crate::web::auth::registry::{Access, Approval, DeviceRegistry};

/// Owner-only discovery file in the server state directory.
pub(crate) const CONTROL_DISCOVERY_FILE: &str = "server-control.json";
/// Exact refusal printed when an offline mutation cannot take the host lock.
pub(crate) const OFFLINE_LOCK_BUSY_MESSAGE: &str = "cannot mutate devices offline: another process holds the device registry lock; stop the other Troupe host and retry";
/// Exact refusal for `devices approve --code` while no server is running.
pub(crate) const OFFLINE_CODE_APPROVAL_MESSAGE: &str = "devices approve --code needs the running troupe-server; start it, or approve by id with `troupe-server devices approve <id>`";
/// The destructive reset confirmation flag. It is long on purpose.
pub(crate) const CONFIRM_RESET_FLAG: &str = "--confirm-destroy-all-devices";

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
    ApproveCode { code: String, access: Option<Access> },
    Approval { setting: ApprovalSetting },
    CanApprove { device_id: String, can_approve: bool },
    Reject { device_id: String },
    Revoke { device_id: String },
    Reset { confirmed: bool },
}

/// `devices approval on|off|status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApprovalSetting {
    Set(bool),
    Status,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DevicesCliParseError {
    Help,
    Message(String),
}

fn usage() -> &'static str {
    "USAGE:\n    troupe-server devices list [--json] [--state-dir <path>]\n    troupe-server devices approve <id> [--access view-only|full-control] [--state-dir <path>]\n    troupe-server devices approve --code <6 digits> [--access view-only|full-control] [--state-dir <path>]\n    troupe-server devices approval on|off|status [--state-dir <path>]\n    troupe-server devices can-approve <id> on|off [--state-dir <path>]\n    troupe-server devices reject <id> [--state-dir <path>]\n    troupe-server devices revoke <id> [--state-dir <path>]\n    troupe-server devices reset --confirm-destroy-all-devices [--state-dir <path>]"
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
    let mut code = None;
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
            "--code" => {
                let value = iter.next().ok_or_else(|| {
                    DevicesCliParseError::Message("missing value for --code".to_string())
                })?;
                if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(DevicesCliParseError::Message(
                        "invalid --code: expected the 6 digits the device shows".to_string(),
                    ));
                }
                code = Some(value.clone());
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
            "missing devices subcommand (list, approve, approval, can-approve, reject, revoke, or reset)".to_string(),
        ));
    };
    let operands = &positional[1..];
    if code.is_some() && verb != "approve" {
        return Err(DevicesCliParseError::Message(format!(
            "--code is only for devices approve, not devices {verb}"
        )));
    }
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
        "approve" if code.is_some() => {
            if !operands.is_empty() || json || confirm_reset {
                return Err(DevicesCliParseError::Message(
                    "devices approve takes either a device id or --code, not both".to_string(),
                ));
            }
            DevicesCommand::ApproveCode {
                code: code.unwrap_or_default(),
                access,
            }
        }
        "approval" => {
            if json || access.is_some() || confirm_reset {
                return Err(DevicesCliParseError::Message(
                    "devices approval accepts only on, off, status and --state-dir".to_string(),
                ));
            }
            let setting = match operands {
                [value] if value == "on" => ApprovalSetting::Set(true),
                [value] if value == "off" => ApprovalSetting::Set(false),
                [value] if value == "status" => ApprovalSetting::Status,
                _ => {
                    return Err(DevicesCliParseError::Message(
                        "devices approval requires on, off, or status".to_string(),
                    ));
                }
            };
            DevicesCommand::Approval { setting }
        }
        "can-approve" => {
            if json || access.is_some() || confirm_reset {
                return Err(DevicesCliParseError::Message(
                    "devices can-approve accepts only a device id, on or off, and --state-dir".to_string(),
                ));
            }
            let (device_id, can_approve) = match operands {
                [id, value] if value == "on" => (id.clone(), true),
                [id, value] if value == "off" => (id.clone(), false),
                _ => {
                    return Err(DevicesCliParseError::Message(
                        "devices can-approve requires a device id, then on or off".to_string(),
                    ));
                }
            };
            DevicesCommand::CanApprove { device_id, can_approve }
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
    /// What the device waits for: `pending` (enrollment), `changes` (a
    /// request to make changes), or `-`.
    pub request: String,
    /// Whether the device may approve agent actions right now.
    pub can_approve: bool,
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
            troupe_protocol::ws::DeviceOrigin::Connect => "connect",
            troupe_protocol::ws::DeviceOrigin::Compat => "compat",
        }
        .to_string(),
        request: request_text(device).to_string(),
        can_approve: device.can_approve,
        revoked: device.revoked,
        last_seen: device.last_seen,
    }
}

fn request_text(device: &DevicePublic) -> &'static str {
    if device.revoked {
        "-"
    } else if matches!(device.approval, troupe_protocol::ws::DeviceApproval::Pending) {
        "pending"
    } else if device.changes_requested {
        "changes"
    } else {
        "-"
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
        "ID                                   NAME                     PLATFORM   ACCESS        APPROVAL   ORIGIN           REQUEST  CAN APPROVE  REVOKED  LAST SEEN\n",
    );
    for device in devices {
        out.push_str(&format!(
            "{:<36} {:<24} {:<10} {:<13} {:<10} {:<16} {:<8} {:<12} {:<8} {}\n",
            device.id,
            device.name,
            device.platform,
            device.access,
            device.approval,
            device.origin,
            device.request,
            device.can_approve,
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
    Approval(bool),
    CanApprove { device: DevicePublic, on: bool },
    Rejected(String),
    Revoked(String),
    Reset,
}

#[path = "server_devices_discovery.rs"]
mod discovery;
#[path = "server_devices_client.rs"]
mod client;
use client::running_command;
pub(crate) use discovery::{control_ports, remove_control_discovery, write_control_discovery};

pub(crate) use crate::server_devices_control::{
    control_devices_access, control_devices_approval_get, control_devices_approval_post,
    control_devices_approve, control_devices_approve_code, control_devices_can_approve, control_devices_list,
    control_devices_reject, control_devices_revoke,
};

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

/// The registry an offline write changes. A state dir with none yet gets the one the host's
/// first start writes (asking before a new device joins, under the computer's name), never
/// `load`'s approval-off default; an existing registry keeps its saved choice.
fn load_for_write(state_dir: &Path) -> Result<DeviceRegistry, String> {
    DeviceRegistry::seed_new_install(state_dir).map_err(|error| registry_error("create the device registry", error))?;
    DeviceRegistry::load(state_dir).map_err(|error| registry_error("load the device registry", error))
}

fn offline_approval(state_dir: &Path, setting: ApprovalSetting) -> Result<CommandOutcome, String> {
    let ApprovalSetting::Set(require) = setting else {
        return match DeviceRegistry::load_existing(state_dir) {
            Ok(registry) => Ok(CommandOutcome::Approval(registry.require_approval)),
            Err(persistence::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(CommandOutcome::Approval(crate::web::auth::registry::NEW_INSTALL_REQUIRES_APPROVAL))
            }
            Err(error) => Err(registry_error("read the device registry", error)),
        };
    };
    let _locks = offline_lock(state_dir)?;
    let mut registry = load_for_write(state_dir)?;
    registry.require_approval = require;
    registry
        .save(state_dir)
        .map_err(|error| registry_error("save the approval setting", error))?;
    Ok(CommandOutcome::Approval(require))
}

fn offline_mutate(state_dir: &Path, command: &DevicesCommand) -> Result<CommandOutcome, String> {
    if let DevicesCommand::Approval { setting } = command {
        return offline_approval(state_dir, *setting);
    }
    let _locks = offline_lock(state_dir)?;
    match command {
        // The running server checks a code exactly as `devices.approve` does,
        // including the policy cap on a request to make changes. Offline there
        // is no policy or change-request state to check it against.
        DevicesCommand::ApproveCode { .. } => Err(OFFLINE_CODE_APPROVAL_MESSAGE.to_string()),
        DevicesCommand::Approve { device_id, access } => {
            let mut registry = load_for_write(state_dir)?;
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
        DevicesCommand::CanApprove { device_id, can_approve } => {
            let mut registry = load_for_write(state_dir)?;
            let current = find_device(&registry, device_id)?;
            crate::web::auth::devices::ensure_can_approve_editable(&current)
                .map_err(|error| error.message.to_string())?;
            registry
                .set_can_approve(state_dir, device_id, *can_approve)
                .map_err(|error| registry_error("change whether the device can approve", error))?;
            let device = find_device(&registry, device_id)?;
            Ok(CommandOutcome::CanApprove {
                device: crate::web::auth::devices::public_device(&device),
                on: *can_approve,
            })
        }
        DevicesCommand::Reject { device_id } => {
            let mut registry = load_for_write(state_dir)?;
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
            let mut registry = load_for_write(state_dir)?;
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
        DevicesCommand::List { .. } | DevicesCommand::Approval { .. } => {
            unreachable!("offline reads and the approval setting do not reach the device mutation path")
        }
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
        CommandOutcome::Approval(require) => {
            let text = if require {
                "on: new devices wait for your approval"
            } else {
                "off: devices signed in to your Troupe Connect account get full access"
            };
            writeln!(out, "approval for new devices is {text}")
                .map_err(|error| format!("could not write output: {error}"))?;
        }
        CommandOutcome::CanApprove { device, on } => {
            let text = match (on, device.can_approve) {
                (true, true) => "can now approve agent actions",
                (true, false) => "can approve agent actions once it has full control",
                (false, _) => "can no longer approve agent actions",
            };
            writeln!(out, "device {} {text}", device.id)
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
