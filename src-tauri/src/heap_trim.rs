//! Hand freed heap back to the OS after large history reads (#2251).
//!
//! Opening a long chat parses its whole JSONL log on a blocking-pool thread:
//! a 160 MB `tool-calls.jsonl` becomes ~2 GB of transient
//! `serde_json::Value`s. glibc keeps the freed pages in the thread's malloc
//! arena, and each blocking-pool thread may use a different arena (up to
//! 8 × cores), so successive opens strand ~2 GB each until the kernel OOM
//! killer takes the server. `malloc_trim(0)` releases the free pages of every
//! arena.
//!
//! A read of at least [`LARGE_READ_BYTES`] calls [`note_read`]. A single
//! background thread then trims on each of the next [`TRIM_TICKS`] ticks: the
//! caller usually still holds the parsed records when the first tick fires,
//! and drops them before the second. Idle hosts never trim. On targets
//! without glibc this only counts reads.

use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(all(target_os = "linux", target_env = "gnu"))]
use std::sync::OnceLock;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
use std::time::Duration;

/// Reads smaller than this never schedule a trim.
pub(crate) const LARGE_READ_BYTES: u64 = 8 * 1024 * 1024;

/// How many ticks after the last large read keep trimming.
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
pub(crate) const TRIM_TICKS: u8 = 2;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
const TICK: Duration = Duration::from_secs(10);

/// Large-read bytes since the trimmer's last tick.
static PENDING_BYTES: AtomicU64 = AtomicU64::new(0);

/// Large-read bytes over the process lifetime (never reset; read by tests).
static NOTED_BYTES: AtomicU64 = AtomicU64::new(0);

/// Record that `bytes` were just read into memory. A large read schedules a
/// heap trim; a small one is ignored.
pub(crate) fn note_read(bytes: usize) {
    let bytes = bytes as u64;
    if bytes < LARGE_READ_BYTES {
        return;
    }
    PENDING_BYTES.fetch_add(bytes, Ordering::Relaxed);
    NOTED_BYTES.fetch_add(bytes, Ordering::Relaxed);
    ensure_trimmer();
}

/// Total large-read bytes noted so far.
#[cfg(test)]
pub(crate) fn noted_bytes() -> u64 {
    NOTED_BYTES.load(Ordering::Relaxed)
}

/// When to trim. Each tick, the trimmer passes the large-read bytes seen
/// since the previous tick. Any bytes re-arm [`TRIM_TICKS`] trims.
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
#[derive(Debug, Default)]
pub(crate) struct TrimSchedule {
    ticks_left: u8,
}

#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
impl TrimSchedule {
    /// Whether this tick should trim.
    pub(crate) fn tick(&mut self, pending_bytes: u64) -> bool {
        if pending_bytes > 0 {
            self.ticks_left = TRIM_TICKS;
        }
        if self.ticks_left == 0 {
            return false;
        }
        self.ticks_left -= 1;
        true
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn ensure_trimmer() {
    static TRIMMER: OnceLock<()> = OnceLock::new();
    TRIMMER.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("heap-trim".into())
            .spawn(trimmer_loop);
        if let Err(error) = spawned {
            log::warn!("[heap-trim] could not start the trimmer thread: {error}");
        }
    });
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn ensure_trimmer() {}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trimmer_loop() {
    let mut schedule = TrimSchedule::default();
    loop {
        std::thread::sleep(TICK);
        let pending = PENDING_BYTES.swap(0, Ordering::Relaxed);
        if !schedule.tick(pending) {
            continue;
        }
        let before = resident_kb();
        // SAFETY: `malloc_trim` only returns free pages to the kernel; it
        // takes each arena's lock and is safe to call from any thread.
        let released = unsafe { libc::malloc_trim(0) } == 1;
        let after = resident_kb();
        log::info!(
            "[heap-trim] trimmed after large reads read_bytes={pending} released={released} \
             rss_kb_before={before} rss_kb_after={after}"
        );
    }
}

/// Resident set size in KiB from `/proc/self/statm` (0 when unreadable).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn resident_kb() -> u64 {
    let pages = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|statm| statm.split_whitespace().nth(1)?.parse::<u64>().ok())
        .unwrap_or(0);
    // SAFETY: `sysconf` has no preconditions.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    pages * u64::try_from(page_size).unwrap_or(4096) / 1024
}

#[cfg(test)]
#[path = "heap_trim_tests.rs"]
mod tests;
