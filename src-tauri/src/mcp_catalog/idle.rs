//! Unloads the catalog after [`IDLE_WINDOW`] without a request.
//!
//! A loaded release catalog is about 110,000 items. One task per load waits
//! for the window to pass, drops the catalog and ends, so an unloaded catalog
//! has no timer. The next request loads it again from the embedded snapshot
//! and the sync cache. A catalog those two cannot rebuild stays loaded.
//!
//! Syncs and status reads are not use: a sync runs every hour and an open
//! settings page reads the status every minute, so either would keep the
//! catalog loaded forever.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flate2::read::GzDecoder;
use parking_lot::{Mutex, RwLock};
use tokio::time::Instant;

use super::snapshot::{LoadedCatalog, McpCatalogSource};
use super::sync::{self, RegistryCache};

/// A reload takes seconds on a release catalog, so this is long enough to
/// cover the pauses of someone who is still browsing.
pub(super) const IDLE_WINDOW: Duration = Duration::from_secs(30 * 60);

/// The cache's scalar fields come before its rows and fit in this.
const CACHE_HEAD_BYTES: u64 = 256;
const CACHE_ROWS_KEY: &[u8] = b",\"servers\":";

/// The mean JSON size of a registry row: 90.6 MB for 110,254 rows on
/// 2026-12-29. Heap trims need only the order of magnitude.
const JSON_BYTES_PER_ROW: usize = 800;

pub(super) struct IdleState {
    last_used: Mutex<Instant>,
    /// Source and size of the catalog that was unloaded last.
    unloaded: Mutex<Option<(McpCatalogSource, usize)>>,
    #[cfg(test)]
    noted: Mutex<Vec<usize>>,
}

impl IdleState {
    pub(super) fn new() -> Self {
        Self {
            last_used: Mutex::new(Instant::now()),
            unloaded: Mutex::new(None),
            #[cfg(test)]
            noted: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn touch(&self) {
        *self.last_used.lock() = Instant::now();
    }

    pub(super) fn unloaded(&self) -> Option<(McpCatalogSource, usize)> {
        self.unloaded.lock().clone()
    }

    /// Schedules a heap trim after `rows` rows were parsed or dropped.
    pub(super) fn note_rows(&self, rows: usize) {
        // The trimmer's own counter is shared by every test in the process.
        #[cfg(test)]
        self.noted.lock().push(rows);
        crate::heap_trim::note_read(rows.saturating_mul(JSON_BYTES_PER_ROW));
    }

    fn idle_for(&self) -> Duration {
        Instant::now().saturating_duration_since(*self.last_used.lock())
    }

    fn expires_at(&self) -> Instant {
        *self.last_used.lock() + IDLE_WINDOW
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Unloaded,
    /// A request came in, so the window starts again.
    Used,
    /// The disk cannot rebuild this catalog.
    Kept,
}

/// The parts of the service one load needs, and its unload after it.
#[derive(Clone)]
pub(super) struct IdleWatch {
    pub(super) state: Arc<IdleState>,
    pub(super) load_gate: Arc<Mutex<()>>,
    pub(super) catalog: Arc<RwLock<Option<Arc<LoadedCatalog>>>>,
    pub(super) state_dir: Arc<Mutex<Option<PathBuf>>>,
    pub(super) snapshot: McpCatalogSource,
}

impl IdleWatch {
    pub(super) async fn run(self) {
        loop {
            tokio::time::sleep_until(self.state.expires_at()).await;
            let watch = self.clone();
            match tokio::task::spawn_blocking(move || watch.unload_if_idle()).await {
                Ok(Outcome::Unloaded) => return,
                Ok(Outcome::Used) => {}
                Ok(Outcome::Kept) => tokio::time::sleep(IDLE_WINDOW).await,
                Err(error) => {
                    log::error!("[mcp-catalog] unload task failed: {error}");
                    tokio::time::sleep(IDLE_WINDOW).await;
                }
            }
        }
    }

    /// Holds the load gate, so no load or sync commit runs between the disk
    /// check and the unload. Blocking.
    fn unload_if_idle(&self) -> Outcome {
        let _gate = self.load_gate.lock();
        if self.state.idle_for() < IDLE_WINDOW {
            return Outcome::Used;
        }
        let Some(catalog) = self.catalog.read().as_ref().map(Arc::clone) else {
            return Outcome::Unloaded;
        };
        let dir = self.state_dir.lock().clone();
        if !survives_reload(dir.as_deref(), &self.snapshot, &catalog.source) {
            log::warn!(
                "[mcp-catalog] idle catalog kept loaded, the sync cache on disk does not hold it items={} cursor={}",
                catalog.items.len(),
                catalog.source.updated_at.as_deref().unwrap_or("")
            );
            return Outcome::Kept;
        }
        // Under the write lock: a request touches the state before it reads the
        // slot, so it is either seen here or finds the slot empty and reloads.
        let mut slot = self.catalog.write();
        let idle = self.state.idle_for();
        if idle < IDLE_WINDOW {
            return Outcome::Used;
        }
        let items = catalog.items.len();
        // Before the slot empties, so a status read finds one or the other.
        *self.state.unloaded.lock() = Some((catalog.source.clone(), items));
        let unloaded = slot.take();
        drop(slot);
        drop((catalog, unloaded));
        self.state.note_rows(items);
        log::info!(
            "[mcp-catalog] catalog unloaded items={items} idle_secs={}",
            idle.as_secs()
        );
        Outcome::Unloaded
    }
}

/// Whether a load from `dir` publishes the catalog of `loaded` again. Each
/// sync commit moves the cursor of the catalog and of the cache together, so
/// equal sources mean equal rows.
pub(super) fn survives_reload(
    dir: Option<&Path>,
    snapshot: &McpCatalogSource,
    loaded: &McpCatalogSource,
) -> bool {
    let cached = dir.and_then(|dir| cached_source(dir, snapshot));
    cached.as_ref().unwrap_or(snapshot) == loaded
}

/// The source a load would publish from the sync cache. Reads the whole file,
/// which checks its gzip checksum, but parses no rows.
fn cached_source(dir: &Path, snapshot: &McpCatalogSource) -> Option<McpCatalogSource> {
    let file = fs::File::open(dir.join(sync::CACHE_FILE)).ok()?;
    let mut json = GzDecoder::new(file).take(sync::MAX_CACHE_JSON_BYTES + 1);
    let mut head = Vec::new();
    json.by_ref()
        .take(CACHE_HEAD_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    let rest = io::copy(&mut json, &mut io::sink()).ok()?;
    if head.len() as u64 + rest > sync::MAX_CACHE_JSON_BYTES {
        return None;
    }
    let rows_at = head
        .windows(CACHE_ROWS_KEY.len())
        .position(|window| window == CACHE_ROWS_KEY)?;
    head.truncate(rows_at);
    head.extend_from_slice(CACHE_ROWS_KEY);
    head.extend_from_slice(b"{}}");
    let cache: RegistryCache = serde_json::from_slice(&head).ok()?;
    let cache = sync::usable_cache(cache, snapshot)?;
    Some(sync::published_source(snapshot, &cache))
}

#[cfg(test)]
#[path = "idle_tests.rs"]
mod tests;
