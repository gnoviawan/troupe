//! Resolved MCP server icons, kept in memory and on disk so a restart does
//! not refetch. A found icon stays fresh for a week; a miss is retried after a
//! day. Keys are SHA-256 hashes of the lookup facts, so file names say
//! nothing about the servers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::sources::IconInput;
use super::McpServerIcon;

pub(crate) const FRESH_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
pub(crate) const FAILED_TTL: Duration = Duration::from_secs(24 * 60 * 60);
/// Files untouched this long are removed when the cache opens.
const PRUNE_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MAX_MEMORY_ENTRIES: usize = 512;
const MAGIC: &str = "troupe-mcp-server-icon/1";

pub(crate) type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stored {
    magic: String,
    at: u64,
    icon: Option<McpServerIcon>,
}

#[derive(Debug, Clone)]
struct Entry {
    at: SystemTime,
    icon: Option<McpServerIcon>,
}

pub(crate) struct IconStore {
    dir: Option<PathBuf>,
    memory: Mutex<HashMap<String, Entry>>,
    clock: Clock,
}

/// The cache key of a lookup: a hex SHA-256 of its facts.
pub(crate) fn key(input: &IconInput) -> String {
    let facts = serde_json::to_vec(input).unwrap_or_default();
    format!("{:x}", Sha256::digest(&facts))
}

fn secs(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl IconStore {
    /// A store that keeps entries in `dir` too (`None`: memory only).
    pub(crate) fn new(dir: Option<PathBuf>, clock: Clock) -> Self {
        if let Some(dir) = &dir {
            if let Err(error) = fs::create_dir_all(dir) {
                super::boundary_warn(&format!("icon cache directory unavailable: {error}"));
            }
        }
        Self {
            dir,
            memory: Mutex::new(HashMap::new()),
            clock,
        }
    }

    fn fresh(&self, entry: &Entry) -> bool {
        let ttl = if entry.icon.is_some() {
            FRESH_TTL
        } else {
            FAILED_TTL
        };
        (self.clock)()
            .duration_since(entry.at)
            .is_ok_and(|age| age < ttl)
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(format!("{key}.json")))
    }

    /// The cached answer for `key` while it is fresh: `Some(None)` is a
    /// remembered miss.
    pub(crate) fn get(&self, key: &str) -> Option<Option<McpServerIcon>> {
        if let Some(entry) = self.memory.lock().get(key) {
            if self.fresh(entry) {
                return Some(entry.icon.clone());
            }
        }
        let stored: Stored = fs::read(self.path(key)?)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())?;
        if stored.magic != MAGIC {
            return None;
        }
        let entry = Entry {
            at: UNIX_EPOCH + Duration::from_secs(stored.at),
            icon: stored.icon,
        };
        if !self.fresh(&entry) {
            return None;
        }
        let icon = entry.icon.clone();
        self.remember(key, entry);
        Some(icon)
    }

    pub(crate) fn put(&self, key: &str, icon: Option<McpServerIcon>) {
        let at = (self.clock)();
        if let Some(path) = self.path(key) {
            let stored = Stored {
                magic: MAGIC.to_string(),
                at: secs(at),
                icon: icon.clone(),
            };
            let written = serde_json::to_vec(&stored)
                .map_err(|error| error.to_string())
                .and_then(|bytes| write_atomic(&path, &bytes).map_err(|e| e.to_string()));
            if let Err(error) = written {
                super::boundary_warn(&format!("icon cache write failed: {error}"));
            }
        }
        self.remember(key, Entry { at, icon });
    }

    fn remember(&self, key: &str, entry: Entry) {
        let mut memory = self.memory.lock();
        if memory.len() >= MAX_MEMORY_ENTRIES && !memory.contains_key(key) {
            if let Some(oldest) = memory
                .iter()
                .min_by_key(|(_, entry)| entry.at)
                .map(|(key, _)| key.clone())
            {
                memory.remove(&oldest);
            }
        }
        memory.insert(key.to_string(), entry);
    }

    /// Remove cache files not written for [`PRUNE_AFTER`]: entries for
    /// servers that were edited or removed.
    pub(crate) fn prune(&self) {
        let Some(dir) = &self.dir else {
            return;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let now = (self.clock)();
        let mut removed = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let stale = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > PRUNE_AFTER));
            if stale && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        if removed > 0 {
            super::boundary_info(&format!("icon cache pruned {removed} stale entries"));
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}
