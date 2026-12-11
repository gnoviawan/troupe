//! Owner-only running-server discovery.
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use super::CONTROL_DISCOVERY_FILE;
use crate::web::auth::persistence;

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

pub(super) fn control_ports(state_dir: &Path) -> Result<Vec<u16>, String> {
    // The owner-only discovery document is the only port source. In particular
    // there is no guessing at the configured/default port: a stale guess could
    // send the host-local credential to whichever unrelated local process now
    // owns that port.
    Ok(read_control_discovery(state_dir)?
        .map(|discovery| vec![discovery.port])
        .unwrap_or_default())
}


#[cfg(test)]
#[path = "server_devices_discovery_tests.rs"]
mod tests;
