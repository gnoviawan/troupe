use std::cell::RefCell;
use std::fmt::{self, Write as _};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::catalog::TelemetryEvent;
use super::debug_image;
use super::exception::ExceptionReport;
use super::sender::{Queued, SendOutcome, Transport};
use super::state::InstallId;

pub const PREFIX: &str = "crash-";
pub const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
pub const MAX_FILES: usize = 20;
pub const TEST_PANIC_ENV: &str = "TROUPE_TELEMETRY_TEST_PANIC";

static WRITTEN_THIS_RUN: AtomicUsize = AtomicUsize::new(0);

/// Written only while error reports are granted, so a crash captured before a
/// grant never exists to be sent after it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrashRecord {
    pub captured_at_ms: i64,
    /// Sent as it is. It names the version that crashed, and a later version
    /// may send it.
    pub event: Value,
}

pub struct Panic {
    pub thread: String,
    pub location: String,
    pub message: String,
    pub backtrace: String,
    /// The same frames with their addresses, for [`ExceptionReport::panic`].
    pub addressed_backtrace: String,
}

/// Room for well over the frames a report keeps. A backtrace starts at the
/// panic, so the cut takes the outermost frames.
const MAX_ADDRESSED_BYTES: usize = 64 * 1024;

struct Capped(String);

impl fmt::Write for Capped {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len() + text.len() > MAX_ADDRESSED_BYTES {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

/// The `{:#}` form is the only one in which std prints addresses.
pub(super) fn addressed(backtrace: &std::backtrace::Backtrace) -> String {
    let mut out = Capped(String::new());
    if write!(out, "{backtrace:#}").is_err() {
        let whole_lines = out.0.rfind('\n').unwrap_or(0);
        out.0.truncate(whole_lines);
    }
    out.0
}

impl Panic {
    fn capture(info: &std::panic::PanicHookInfo<'_>) -> Self {
        let location = info.location().map_or_else(
            || "<unknown location>".to_string(),
            |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
        );
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string());
        let backtrace = std::backtrace::Backtrace::force_capture();
        Self {
            thread: std::thread::current()
                .name()
                .unwrap_or("<unnamed>")
                .to_string(),
            location,
            message,
            backtrace: backtrace.to_string(),
            addressed_backtrace: addressed(&backtrace),
        }
    }

    pub fn log_line(&self) -> String {
        format!(
            "thread '{}' panicked at {}: {}\n{}",
            self.thread, self.location, self.message, self.backtrace
        )
    }
}

thread_local! {
    /// Where [`quietly`] panicked, while it runs.
    static QUIET: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs `f`, which reads what must not reach a log. The message of a panic may
/// quote it ("byte index 5 is not a char boundary of ..."), so nobody gets that
/// message: `Err` has only the place in the code.
pub fn quietly<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    let before = QUIET.replace(Some(String::new()));
    let result = catch_unwind(AssertUnwindSafe(f));
    let place = QUIET.replace(before).unwrap_or_default();
    result.map_err(|_| place)
}

/// Notes a panic inside [`quietly`]. Answers whether it was one.
fn was_quiet(info: &std::panic::PanicHookInfo<'_>) -> bool {
    let note = |quiet: &RefCell<Option<String>>| {
        let mut quiet = quiet.borrow_mut();
        let Some(place) = quiet.as_mut() else {
            return false;
        };
        if let Some(at) = info.location() {
            *place = at.to_string();
        }
        true
    };
    // A thread that ends has none any more.
    QUIET.try_with(note).unwrap_or(false)
}

pub fn install_panic_hook(log: fn(&Panic)) {
    debug_image::locate();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if was_quiet(info) {
            return;
        }
        let panic = Panic::capture(info);
        log_then_record(&panic, super::installed().as_deref(), log);
        previous(info);
    }));
}

/// Logs first: the local log line must survive a slow or failing scrub.
pub(super) fn log_then_record(
    panic: &Panic,
    telemetry: Option<&super::Telemetry>,
    log: impl FnOnce(&Panic),
) {
    log(panic);
    if let Some(telemetry) = telemetry {
        record(telemetry, panic);
    }
}

pub(super) fn record(telemetry: &super::Telemetry, panic: &Panic) {
    let Some(install_id) = telemetry.crash_install_id() else {
        return;
    };
    if WRITTEN_THIS_RUN.fetch_add(1, Ordering::Relaxed) >= MAX_FILES {
        return;
    }
    let report = ExceptionReport::panic(
        &panic.message,
        &panic.location,
        &panic.addressed_backtrace,
        debug_image::located(),
    );
    let now = Utc::now();
    let queued = Queued {
        program: telemetry.program(),
        ..Queued::new(TelemetryEvent::Exception(report), install_id, now)
    };
    let record = CrashRecord {
        captured_at_ms: now.timestamp_millis(),
        event: queued.to_wire(),
    };
    let _ = write(&telemetry.spool_dir(), &record);
}

pub fn write(dir: &Path, record: &CrashRecord) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let id = Uuid::new_v4();
    let tmp = dir.join(format!("{PREFIX}{id}.tmp"));
    let path = dir.join(format!("{PREFIX}{id}.json"));
    let body = serde_json::to_vec(record).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Deletes every crash record, half-written ones included, so turning error
/// reports off also drops the reports captured while they were on.
pub fn clear(dir: &Path) {
    for path in every_crash_file(dir) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn is_crash_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(PREFIX))
}

fn every_crash_file(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_crash_file(path))
        .collect()
}

fn is_finished(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "json")
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CrashDrain {
    pub delivered: usize,
    pub removed: usize,
    pub stalled: bool,
}

/// `current_id` is the install ID, or `None` while error reports are off. It
/// is asked again for each send, so turning them off stops a drain in
/// progress. A record of another ID is deleted: a panic during a reset can
/// write one after the reset cleared the files. A record whose file is gone is
/// not sent: turning error reports off deletes the files, and they may be on
/// again by now.
pub async fn drain(
    dir: &Path,
    transport: &Transport,
    current_id: impl Fn() -> Option<InstallId>,
) -> CrashDrain {
    let mut drained = CrashDrain::default();
    let now_ms = Utc::now().timestamp_millis();
    let max_age_ms = i64::try_from(MAX_AGE.as_millis()).unwrap_or(i64::MAX);
    let mut kept: Vec<(PathBuf, CrashRecord)> = Vec::new();
    for path in every_crash_file(dir) {
        let record = is_finished(&path)
            .then(|| std::fs::read(&path).ok())
            .flatten()
            .and_then(|body| serde_json::from_slice::<CrashRecord>(&body).ok())
            .filter(|record| now_ms.saturating_sub(record.captured_at_ms) <= max_age_ms);
        match record {
            Some(record) => kept.push((path, record)),
            None => {
                let _ = std::fs::remove_file(&path);
                drained.removed += 1;
            }
        }
    }
    kept.sort_by_key(|(_, record)| std::cmp::Reverse(record.captured_at_ms));
    for (path, _) in kept.drain(MAX_FILES.min(kept.len())..) {
        let _ = std::fs::remove_file(&path);
        drained.removed += 1;
    }
    for (path, record) in kept.into_iter().rev() {
        let Some(install_id) = current_id() else {
            break;
        };
        if !path.exists() {
            continue;
        }
        if record.event["distinct_id"] != install_id.to_wire() {
            let _ = std::fs::remove_file(&path);
            drained.removed += 1;
            continue;
        }
        let body = serde_json::to_vec(&json!({ "batch": [record.event] })).unwrap_or_default();
        let may_leave = || current_id() == Some(install_id) && path.exists();
        match transport.post(|| may_leave().then(|| body.clone())).await {
            SendOutcome::Delivered => drained.delivered += 1,
            SendOutcome::Withheld => drained.removed += 1,
            SendOutcome::Drop(reason) => {
                tracing::warn!(target: "telemetry", %reason, "crash report rejected, dropped");
            }
            SendOutcome::Retry(_) => {
                drained.stalled = true;
                break;
            }
        }
        let _ = std::fs::remove_file(&path);
    }
    drained
}

pub fn test_panic_if_requested() {
    #[cfg(debug_assertions)]
    if std::env::var(TEST_PANIC_ENV).is_ok_and(|value| value.trim() == "1") {
        panic!("{TEST_PANIC_ENV}=1: forced test panic");
    }
}
