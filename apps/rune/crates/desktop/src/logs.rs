//! The app's log: every `log` line, with a UTC time, level and target, appended to
//! `troupe-rune.log` in the Tauri app's log directory (`app_log_dir`), beside its
//! `termul.log`. A file past 5 MB at launch moves to `.prev`, as the Tauri app keeps one old
//! file. Debug builds also print to stderr. `RUST_LOG` sets the level (`info` by default: the
//! GPU and socket crates' debug lines fill megabytes a minute). Panics land in the file; the
//! first one on the app's own thread also lands in `last-crash.txt` beside it, for the next
//! start's crash prompt (a worker thread's panic is not the app closing).
//!
//! The Help menu's log actions read the same file.
//!

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use log::{LevelFilter, Log, Metadata, Record};

pub const FILE_NAME: &str = "troupe-rune.log";
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// The crash the panic hook leaves for the next start's prompt, beside the log.
pub const CRASH_FILE: &str = "last-crash.txt";
/// Most bytes of the app log attached to a crash report.
pub const ATTACH_MAX_BYTES: u64 = 64 * 1024;
/// Most bytes of `last-crash.txt` read back. A release backtrace stays far below this, and
/// the bounded file plus the log tail keeps the report under `/log/report-bug`'s 256 KiB cap.
const CRASH_MAX_BYTES: u64 = 64 * 1024;

struct FileLog {
    file: Option<Mutex<File>>,
    stderr: bool,
    level: LevelFilter,
}

impl Log for FileLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {} {}\n",
            timestamp(SystemTime::now()),
            record.level(),
            record.target(),
            record.args()
        );
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            let _ = file.write_all(line.as_bytes());
        }
        if self.stderr {
            eprint!("{line}");
        }
    }

    fn flush(&self) {
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            let _ = file.flush();
        }
    }
}

/// What `init` opened.
#[derive(Debug, PartialEq, Eq)]
pub struct Startup {
    /// The log file this run writes.
    pub file: PathBuf,
    /// Whether the previous log was over the bound and moved to `.prev` at this launch.
    pub rotated: bool,
}

/// Installs the logger and the panic hook. A log file that can't open leaves stderr only, and
/// says why there.
pub fn init(log_dir: &Path) -> Startup {
    let path = log_dir.join(FILE_NAME);
    let opened = open(&path);
    if let Err(e) = &opened {
        eprintln!("[logs] cannot open {}: {e}; logging to stderr only", path.display());
    }
    let rotated = opened.as_ref().is_ok_and(|(_, rotated)| *rotated);
    let file = opened.map(|(file, _)| file);
    let level = level(std::env::var("RUST_LOG").ok().as_deref());
    let logger = FileLog {
        stderr: cfg!(debug_assertions) || file.is_err(),
        file: file.ok().map(Mutex::new),
        level,
    };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(level);
    }
    let crash = crash_file(log_dir);
    let _ = CRASH_PATH.set(crash.clone());
    // A panic is only the app closing unexpectedly when it runs on the thread that runs the
    // app. A worker thread's panic (a socket reader, an agent's stderr pump) is contained by
    // that thread while the app keeps going, so it must record nothing and must not use up the
    // first-panic slot. A panic this thread later recovers with `catch_unwind` cannot be told
    // apart from a fatal one inside the hook — both run the hook before the unwind — so the
    // app's own thread is the line drawn here.
    let app_thread = std::thread::current().id();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("[panic] {info}");
        log::logger().flush();
        let thread = std::thread::current().id();
        if thread != app_thread {
            log::error!("[panic] on a worker thread; the app keeps running and no crash is recorded");
        } else if is_first_app_panic(thread, app_thread, &FIRST_PANIC) {
            // The first panic is the root cause: a later panic during the shutdown it causes
            // must not replace it.
            write_crash(&crash, &info.to_string(), &std::backtrace::Backtrace::force_capture().to_string());
        } else {
            log::error!("[panic] a later panic; the first crash report is kept");
        }
        previous(info);
    }));
    Startup { file: path, rotated }
}

/// The first panic on the app's thread this run has not happened yet.
static FIRST_PANIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Where the panic hook writes the crash report, for [`recovered_panic`].
static CRASH_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The crash screen caught a panic on the app's thread and the window keeps running, so the
/// crash report its hook just wrote ("Troupe closed unexpectedly" at the next start) is wrong:
/// set it aside, and let a later panic that does end the app be the first again. Returns its
/// text.
pub fn recovered_panic() -> Option<String> {
    FIRST_PANIC.store(true, std::sync::atomic::Ordering::SeqCst);
    let text = CRASH_PATH.get().and_then(|path| {
        let text = read_crash(path.parent()?);
        clear_crash(path);
        text
    });
    log::info!("[panic] recovered by the crash screen; the window keeps running and no crash report is kept");
    text
}

/// Whether a panic on `thread` is the app's crash: it must run on the thread that runs the app
/// and be the first such panic this run, so a later panic during the shutdown it causes cannot
/// replace the root cause. A worker thread's panic never uses up the slot.
fn is_first_app_panic(
    thread: std::thread::ThreadId,
    app: std::thread::ThreadId,
    first: &std::sync::atomic::AtomicBool,
) -> bool {
    thread == app && first.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// Where a panic leaves its report for the next start.
pub fn crash_file(log_dir: &Path) -> PathBuf {
    log_dir.join(CRASH_FILE)
}

/// The crash file's text: what closed, the build, the OS, the message and the backtrace.
pub fn crash_text(version: &str, os: &str, arch: &str, at: &str, message: &str, backtrace: &str) -> String {
    format!(
        "Troupe closed unexpectedly\n\nVersion: {version}\nOS: {os} {arch}\nTime: {at}\n\nMessage:\n{message}\n\nBacktrace:\n{backtrace}\n"
    )
}

/// Writes the crash report the panic hook leaves behind. A failure is logged and never
/// replaces the panic hook's own report to stderr.
fn write_crash(path: &Path, message: &str, backtrace: &str) {
    if let Some(dir) = path.parent()
        && let Err(e) = fs::create_dir_all(dir)
    {
        log::error!("[panic] cannot create {}: {e}", dir.display());
        return;
    }
    let text = crash_text(
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        &timestamp(SystemTime::now()),
        message,
        backtrace,
    );
    if let Err(e) = fs::write(path, text) {
        log::error!("[panic] cannot write {}: {e}", path.display());
    }
}

/// The crash the previous run left, if any. An empty file is no crash and is cleared, so it
/// cannot hide a later one.
pub fn read_crash(log_dir: &Path) -> Option<String> {
    let path = crash_file(log_dir);
    let bytes = fs::read(&path).ok()?;
    if bytes.iter().all(u8::is_ascii_whitespace) {
        clear_crash(&path);
        return None;
    }
    let text = if bytes.len() as u64 > CRASH_MAX_BYTES {
        format!(
            "{}\n[truncated to {CRASH_MAX_BYTES} bytes]\n",
            String::from_utf8_lossy(&bytes[..CRASH_MAX_BYTES as usize])
        )
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Some(text)
}

/// Renames the crash file to `.shown`, so the prompt shows it once. Keeps the file for a
/// user who wants to read it later; an unwritable folder falls back to removing it.
pub fn clear_crash(path: &Path) {
    if fs::symlink_metadata(path).is_err() {
        return;
    }
    let mut shown = path.as_os_str().to_owned();
    shown.push(".shown");
    let shown = PathBuf::from(shown);
    let _ = fs::remove_file(&shown);
    if fs::rename(path, &shown).is_err() && fs::remove_file(path).is_err() {
        log::warn!("[logs] could not clear the crash file");
    }
}

/// The end of a log file, at most `max` bytes and starting on a whole line when cut, with
/// whether anything was dropped.
pub fn tail(path: &Path, max: u64) -> Option<Tail> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let truncated = len > max;
    if truncated {
        file.seek(SeekFrom::Start(len - max)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if truncated && let Some(cut) = text.find('\n') {
        text.drain(..=cut);
    }
    Some(Tail { text, truncated })
}

/// A bounded log tail and whether it dropped the start.
#[derive(Debug, PartialEq, Eq)]
pub struct Tail {
    pub text: String,
    pub truncated: bool,
}

fn open(path: &Path) -> std::io::Result<(File, bool)> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let rotated = fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES);
    if rotated {
        fs::rename(path, path.with_extension("log.prev"))?;
    }
    Ok((OpenOptions::new().create(true).append(true).open(path)?, rotated))
}

/// The log file holding the end of the run that crashed, for the report's attachment: the
/// current one, or the rotated `.prev` when this launch started a fresh file.
pub fn attached_log(log_file: &Path, rotated: bool) -> PathBuf {
    if rotated {
        log_file.with_extension("log.prev")
    } else {
        log_file.to_path_buf()
    }
}

/// The global level `RUST_LOG` names; a module-scoped directive keeps the default.
pub fn level(rust_log: Option<&str>) -> LevelFilter {
    rust_log
        .into_iter()
        .flat_map(|spec| spec.split([',', ' ']))
        .filter(|part| !part.contains('='))
        .filter_map(|part| part.trim().parse().ok())
        .next_back()
        .unwrap_or(LevelFilter::Info)
}

/// `2026-11-27T04:05:06.789Z`.
pub fn timestamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60,
        since.subsec_millis()
    )
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Where "Export Log to Default Directory" writes: Downloads, else the Desktop, as the Tauri
/// app does.
pub fn default_export_dir(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let home = env("HOME").or_else(|| env("USERPROFILE")).map(PathBuf::from)?;
    ["Downloads", "Desktop"]
        .into_iter()
        .map(|dir| home.join(dir))
        .find(|dir| dir.is_dir())
}

/// Copies the log into `dir` as `name`, or `name (1)`, `name (2)`, ... before its extension,
/// creating the file with `create_new`, so an export never replaces an earlier one, even one
/// written between the check and the copy. Returns the file written.
pub fn export_new(log_file: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    log::logger().flush();
    let mut source = File::open(log_file).map_err(|_| "Log file does not exist yet".to_string())?;
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    let candidates = std::iter::once(dir.join(name)).chain((1..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))));
    for dest in candidates {
        match OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(mut file) => {
                std::io::copy(&mut source, &mut file).map_err(|e| format!("Failed to export log file: {e}"))?;
                return Ok(dest);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed to export log file: {e}")),
        }
    }
    Err("Failed to export log file: no unused name".into())
}

/// Copies the log to `dest`, after flushing what is buffered.
pub fn export(log_file: &Path, dest: &Path) -> Result<(), String> {
    log::logger().flush();
    if !log_file.exists() {
        return Err("Log file does not exist yet".into());
    }
    fs::copy(log_file, dest).map(|_| ()).map_err(|e| format!("Failed to export log file: {e}"))
}

pub fn contents(log_file: &Path) -> Result<String, String> {
    log::logger().flush();
    fs::read_to_string(log_file).map_err(|e| format!("Failed to read log file: {e}"))
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
