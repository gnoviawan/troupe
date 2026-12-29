//! Hand freed heap back to the OS (#2251).
//!
//! glibc keeps freed pages in the malloc arena of the thread that used them,
//! and each blocking-pool thread may use a different arena (up to 8 × cores).
//! A burst of allocations on one thread after another (long chat logs, the MCP
//! catalog) strands memory in each arena until the kernel OOM killer takes the
//! server. `malloc_trim(0)` releases the free pages of every arena.
//!
//! One thread, started by [`start`], samples the resident memory every
//! [`TICK_SECS`] seconds and starts a round of trims when either
//!
//! - resident memory grew by [`GROWTH_KB`] since the last trim, whatever
//!   allocated it, or
//! - [`note_read`] saw a read of at least [`LARGE_READ_BYTES`], so a read known
//!   to leave gigabytes behind (a 160 MB log parses into ~2 GB of
//!   `serde_json::Value`s) is trimmed without waiting for growth.
//!
//! A round trims on [`TRIM_TICKS`] ticks: the caller usually still holds its
//! data when the first one fires, and drops it before the second. Then
//! [`QUIET_TICKS`] ticks pass without a trim, which bounds the cost on a busy
//! host. An idle host never trims, because it does not grow. Freed heap below
//! [`GROWTH_KB`] stays until something else grows. On targets without glibc
//! nothing runs.

use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(all(target_os = "linux", target_env = "gnu"))]
use std::time::{Duration, Instant};

/// Reads smaller than this never schedule a trim.
pub(crate) const LARGE_READ_BYTES: u64 = 8 * 1024 * 1024;

/// Resident growth since the last trim that starts a round, in KiB.
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
const GROWTH_KB: u64 = 256 * 1024;

/// How many ticks of a round trim.
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
const TRIM_TICKS: u8 = 2;

/// How many ticks after a round's last trim pass before the next round may
/// start. A longer pause would let more full reads of long chats (~2 GB each)
/// pile up.
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
const QUIET_TICKS: u8 = 2;

#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
const TICK_SECS: u64 = 10;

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
}

/// Total large-read bytes noted so far.
#[cfg(test)]
pub(crate) fn noted_bytes() -> u64 {
    NOTED_BYTES.load(Ordering::Relaxed)
}

/// When to trim.
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
#[derive(Debug)]
struct TrimSchedule {
    /// The lowest resident size since the last trim, or right after it. Growth
    /// counts from here. It follows a fall that no trim caused, so growth back
    /// up from the fall counts too. A trim resets it, so growth that is really
    /// in use starts one round, not one after another.
    floor_kb: u64,
    /// A large read that no round has started for yet.
    large_read: bool,
    round_ticks_left: u8,
}

#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
impl TrimSchedule {
    fn new(rss_kb: u64) -> Self {
        Self {
            floor_kb: rss_kb,
            large_read: false,
            round_ticks_left: 0,
        }
    }

    /// Whether this tick should trim, given the large-read bytes noted since
    /// the previous tick and the resident size now. After a trim, call
    /// [`Self::trimmed`].
    fn tick(&mut self, read_bytes: u64, rss_kb: u64) -> bool {
        self.large_read |= read_bytes > 0;
        self.floor_kb = self.floor_kb.min(rss_kb);
        if self.round_ticks_left == 0 {
            if !self.large_read && rss_kb - self.floor_kb < GROWTH_KB {
                return false;
            }
            self.large_read = false;
            self.round_ticks_left = TRIM_TICKS + QUIET_TICKS;
        }
        self.round_ticks_left -= 1;
        self.round_ticks_left >= QUIET_TICKS
    }

    /// A trim just left the process at `rss_kb`.
    fn trimmed(&mut self, rss_kb: u64) {
        self.floor_kb = rss_kb;
    }
}

/// Start the trimmer thread. Each host binary calls this once at startup.
pub fn start() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let spawned = std::thread::Builder::new()
            .name("heap-trim".into())
            .spawn(trimmer_loop);
        if let Err(error) = spawned {
            log::warn!("[heap-trim] could not start the trimmer thread: {error}");
        }
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trimmer_loop() {
    let mut schedule = TrimSchedule::new(resident_kb());
    loop {
        std::thread::sleep(Duration::from_secs(TICK_SECS));
        let read_bytes = PENDING_BYTES.swap(0, Ordering::Relaxed);
        let before = resident_kb();
        if !schedule.tick(read_bytes, before) {
            continue;
        }
        let started = Instant::now();
        // SAFETY: `malloc_trim` only returns free pages to the kernel; it
        // takes each arena's lock and is safe to call from any thread.
        let released = unsafe { libc::malloc_trim(0) } == 1;
        let trim_ms = started.elapsed().as_millis();
        let after = resident_kb();
        schedule.trimmed(after);
        log::info!(
            "[heap-trim] trimmed freed heap read_bytes={read_bytes} released={released} \
             trim_ms={trim_ms} rss_kb_before={before} rss_kb_after={after}"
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
