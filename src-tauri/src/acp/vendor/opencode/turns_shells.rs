//! Shell commands OpenCode moved to the background. OpenCode completes the
//! tool call at once and names the process in `rawOutput.metadata`. It sends
//! no end event, so the adapter watches that process.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::acp::vendor::{object, text};

/// How often the processes are looked at.
pub(in crate::acp::vendor::opencode) const POLL: Duration = Duration::from_secs(1);

/// One command that runs in the background.
pub(in crate::acp::vendor::opencode) struct Shell {
    /// The session whose tool call started it.
    pub(in crate::acp::vendor::opencode) session: String,
    pub(in crate::acp::vendor::opencode) root: String,
    pub(in crate::acp::vendor::opencode) call: String,
    pub(in crate::acp::vendor::opencode) id: String,
    pub(in crate::acp::vendor::opencode) pid: u32,
    /// Tells this process from a later one with the same pid.
    born: Option<u64>,
    pub(in crate::acp::vendor::opencode) since: Instant,
}

/// The shell a completed tool call left running: its id and process.
pub(in crate::acp::vendor::opencode) fn launched(update: &Value) -> Option<(String, u32)> {
    let meta = &update["rawOutput"]["metadata"];
    if text(update, "status") != Some("completed") || text(meta, "status") != Some("running") {
        return None;
    }
    let id = text(meta, "shellID")?;
    let pid = meta["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .filter(|pid| *pid > 1);
    if pid.is_none() {
        log::info!("[acp-opencode] a background shell names no process; not tracked");
    }
    Some((id.to_string(), pid?))
}

impl Shell {
    pub(in crate::acp::vendor::opencode) fn new(
        session: &str,
        root: &str,
        call: &str,
        id: String,
        pid: u32,
        now: Instant,
    ) -> Self {
        Self {
            session: session.to_string(),
            root: root.to_string(),
            call: call.to_string(),
            id,
            pid,
            born: born(pid),
            since: now,
        }
    }

    pub(in crate::acp::vendor::opencode) fn alive(&self) -> bool {
        alive(self.pid) && (self.born.is_none() || born(self.pid) == self.born)
    }

    /// Mark the call that started this shell, so the driver lists it.
    pub(in crate::acp::vendor::opencode) fn mark(&self, update: &mut Value) {
        object(update, "_meta").insert("terminal_info".into(), json!({ "terminal_id": self.id }));
    }

    /// The update that ends the listing.
    pub(in crate::acp::vendor::opencode) fn exit(&self) -> Value {
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": self.call,
            "_meta": { "terminal_exit": { "terminal_id": self.id } } })
    }
}

#[cfg(unix)]
pub(in crate::acp::vendor::opencode) fn alive(pid: u32) -> bool {
    let Ok(raw) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists; it sends nothing.
    if unsafe { libc::kill(raw, 0) } != 0 {
        return std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    }
    stat(pid).is_none_or(|(state, _)| state != 'Z' && state != 'X')
}

#[cfg(windows)]
pub(in crate::acp::vendor::opencode) fn alive(pid: u32) -> bool {
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::processthreadsapi::OpenProcess;
    use winapi::um::synchapi::WaitForSingleObject;
    use winapi::um::winbase::WAIT_OBJECT_0;
    use winapi::um::winnt::SYNCHRONIZE;

    // SAFETY: OpenProcess returns an owned handle or null.
    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        // ERROR_ACCESS_DENIED: the process exists.
        return std::io::Error::last_os_error().raw_os_error() == Some(5);
    }
    // SAFETY: a zero timeout only polls the handle, which is closed once.
    unsafe {
        let ended = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
        CloseHandle(handle);
        !ended
    }
}

#[cfg(not(any(unix, windows)))]
pub(in crate::acp::vendor::opencode) fn alive(_pid: u32) -> bool {
    false
}

fn born(pid: u32) -> Option<u64> {
    stat(pid).map(|(_, start)| start)
}

/// State and start time from `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn stat(pid: u32) -> Option<(char, u64)> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

#[cfg(not(target_os = "linux"))]
fn stat(_pid: u32) -> Option<(char, u64)> {
    None
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(in crate::acp::vendor::opencode) fn parse_stat(line: &str) -> Option<(char, u64)> {
    // The name may hold spaces and brackets.
    let rest = &line[line.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    // `starttime` is field 22 of the line, the 20th after the name.
    let start = fields.nth(18)?.parse().ok()?;
    Some((state, start))
}
