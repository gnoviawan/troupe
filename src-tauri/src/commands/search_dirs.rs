//! Directory-name match pass for the @-mention filename search (gh-896).
//!
//! `rg --files` only emits files, so a folder named `components` is never a
//! hit of the file pass. This module runs a second `rg --files` walk with the
//! glob `**/*c*o*m*p*/**` (every file under a directory whose name holds the
//! query as a subsequence) plus the same ignore rules as the file pass, then
//! derives the unique root-relative ancestor directories and ranks those whose
//! own name fuzzy-matches the query (`search_rank`). The walk is ripgrep, the
//! derivation is pure.
//!
//! Shared by both transports: the desktop `search_file_names_stream` command
//! and the web `GET /search/file-names` handler. Dir hits are tagged
//! `kind: Some("dir")`, carry root-relative forward-slash paths with no
//! trailing slash, and obey `path_is_ignored` / `rank_search_hits` exactly
//! like file hits. Empty directories are never matched (derived from file
//! paths) - a documented limitation.
//!
//! Logging stays with the callers (`log` on desktop, `tracing` on the web
//! transport); this module reports failures through [`DirSearchOutcome`].

use super::search::{
    build_file_name_search_args, configure_background_command, path_is_ignored,
    reap_rg_child_after_stdout, SearchFileHit,
};
use super::search_rank::{ScoredHits, CANDIDATE_POOL};
use crate::path_validation;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Wire value of `SearchFileHit.kind` for folder hits.
pub(crate) const DIR_KIND: &str = "dir";
/// Maximum folder hits per search (so folders never crowd out files).
pub(crate) const MAX_DIR_HITS: usize = 20;
/// Maximum ignored folder hits kept under `include_ignored` (same cap as files).
const IGNORED_DIR_CAP: usize = 20;

/// Registry key under which the desktop stream registers the dir-pass rg
/// child, so `search_file_names_cancel` stops both passes for one search id.
pub(crate) fn dir_search_registry_key(search_id: &str) -> String {
    format!("{search_id}#dirs")
}

/// Build the ripgrep argv for the directory-name pass: identical to the file
/// pass (`build_file_name_search_args`, including the bare-basename `-g !name`
/// ignore form) except the glob is the folder form `**/*q*u*e*r*y*/**`.
pub(crate) fn build_dir_name_search_args(
    query: &str,
    root_path: &str,
    include_ignored: bool,
) -> Vec<String> {
    let mut args = build_file_name_search_args(query, root_path, include_ignored);
    if let Some(glob) = args
        .iter()
        .position(|a| a == "--iglob")
        .and_then(|i| args.get_mut(i + 1))
    {
        glob.push_str("/**");
    }
    args
}

/// Slash-normalized root prefix (`/abs/root/`) stripped from rg lines so hits
/// are root-relative. Verbatim (`\\?\`) prefixes are removed from the root
/// the same way they are removed from each line.
pub(crate) fn root_prefix_for(validated_root: &str) -> String {
    let normalized = path_validation::strip_verbatim_prefix(validated_root).replace('\\', "/");
    format!("{}/", normalized.trim_end_matches('/'))
}

/// Convert one rg output line into a root-relative, slash-normalized path.
/// `None` when the line is not under `root_prefix` (so an absolute path can
/// never leak into a dir hit).
pub(crate) fn relativize_rg_line(line: &str, root_prefix: &str) -> Option<String> {
    let normalized = path_validation::strip_verbatim_prefix(line).replace('\\', "/");
    normalized
        .strip_prefix(root_prefix)
        .map(|rel| rel.trim_start_matches('/'))
        .filter(|rel| !rel.is_empty())
        .map(str::to_string)
}

/// The dir pass is skipped for queries that cannot match a single directory
/// name (path separators) so no wasted walk is started.
pub(crate) fn dir_search_applies(query: &str) -> bool {
    !query.is_empty() && !query.contains(['/', '\\'])
}

/// Scores each unique ancestor directory once by its own name, bucketed
/// non-ignored / ignored. Pure (no I/O) so it can be unit-tested directly.
pub(crate) struct DirCollector {
    include_ignored: bool,
    seen: HashSet<String>,
    scored: ScoredHits,
}

impl DirCollector {
    pub(crate) fn new(query: &str, include_ignored: bool) -> Self {
        Self {
            include_ignored,
            seen: HashSet::new(),
            scored: ScoredHits::new(query),
        }
    }

    /// Feed one root-relative, slash-normalized FILE path. Every ancestor
    /// directory (the file's own name is excluded) is scored once.
    pub(crate) fn push_path(&mut self, rel_path: &str) {
        for (idx, _) in rel_path.match_indices('/') {
            let dir = &rel_path[..idx];
            if dir.is_empty() || dir.ends_with('/') || self.seen.contains(dir) {
                continue;
            }
            self.seen.insert(dir.to_string());
            // Without `include_ignored` rg already excluded ignored dirs and
            // every hit is `ignored: false` (same as the file pass).
            self.scored.push(SearchFileHit {
                path: dir.to_string(),
                ignored: self.include_ignored && path_is_ignored(dir),
                kind: Some(DIR_KIND),
            });
        }
    }

    /// The best `MAX_DIR_HITS` folders (non-ignored first) and whether any
    /// match was left out.
    pub(crate) fn finish(self) -> (Vec<SearchFileHit>, bool) {
        self.scored.rank(MAX_DIR_HITS, IGNORED_DIR_CAP)
    }
}

/// Result of one dir pass. Failures never fail the file search: callers log
/// `error` and still return their file hits.
#[derive(Debug, Default)]
pub(crate) struct DirSearchOutcome {
    pub hits: Vec<SearchFileHit>,
    pub truncated: bool,
    pub error: Option<String>,
    /// rg lines that were not under the search root and were skipped.
    pub skipped_lines: usize,
}

/// Drain an rg stdout into dir hits. Returns `(outcome, stopped_early)`;
/// `stopped_early` tells the caller to kill rg before reaping.
pub(crate) fn collect_dir_hits<R: BufRead>(
    reader: R,
    root_prefix: &str,
    query: &str,
    include_ignored: bool,
) -> (DirSearchOutcome, bool) {
    let mut collector = DirCollector::new(query, include_ignored);
    let mut outcome = DirSearchOutcome::default();
    let mut stopped_early = false;
    let mut pool_full = false;
    let mut read: usize = 0;
    for line in reader.lines() {
        match line {
            Ok(line) => {
                if read == CANDIDATE_POOL {
                    pool_full = true;
                    stopped_early = true;
                    break;
                }
                read += 1;
                match relativize_rg_line(&line, root_prefix) {
                    Some(rel) => collector.push_path(&rel),
                    None => outcome.skipped_lines += 1,
                }
            }
            Err(e) => {
                outcome.error = Some(format!("dir search stdout read error: {e}"));
                // Stdout is no longer drained: kill rg before reaping so it
                // cannot block on a full pipe.
                stopped_early = true;
                break;
            }
        }
    }
    let (hits, left_out) = collector.finish();
    outcome.hits = hits;
    outcome.truncated = left_out || pool_full;
    (outcome, stopped_early)
}

/// A running dir pass: the rg child (shared so the desktop cancel registry can
/// kill it) plus the collector thread draining its stdout.
pub(crate) struct DirSearch {
    pub child: Arc<Mutex<Child>>,
    join: JoinHandle<DirSearchOutcome>,
}

impl DirSearch {
    /// Kill the rg child without waiting (the collector thread reaps it), so a
    /// following `finish()` returns promptly.
    pub(crate) fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }

    /// Block until the dir pass ends (EOF, cap, cancel kill) and return its
    /// outcome. A panicked collector degrades to an error outcome.
    pub(crate) fn finish(self) -> DirSearchOutcome {
        self.join.join().unwrap_or_else(|_| DirSearchOutcome {
            error: Some("dir search thread panicked".to_string()),
            ..DirSearchOutcome::default()
        })
    }
}

/// Spawn the dir pass. `Ok(None)` when the query cannot match a directory
/// name; `Err` when rg could not be spawned (callers log it and still return
/// their file hits). Runs concurrently with the file pass.
pub(crate) fn start_dir_search(
    rg_path: &str,
    query: &str,
    validated_root: &str,
    include_ignored: bool,
) -> Result<Option<DirSearch>, String> {
    if !dir_search_applies(query) {
        return Ok(None);
    }
    let args = build_dir_name_search_args(query, validated_root, include_ignored);
    let mut command = Command::new(rg_path);
    command
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    configure_background_command(&mut command);
    let mut child = command
        .spawn()
        .map_err(|e| format!("dir search rg spawn failed (path: {rg_path}): {e}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("dir search failed to capture rg stdout".to_string());
    };

    let child = Arc::new(Mutex::new(child));
    let thread_child = Arc::clone(&child);
    let root_prefix = root_prefix_for(validated_root);
    let query = query.to_string();
    let join = std::thread::Builder::new()
        .name("file-name-dir-search".to_string())
        .spawn(move || {
            let (mut outcome, stopped_early) = collect_dir_hits(
                BufReader::new(stdout),
                &root_prefix,
                &query,
                include_ignored,
            );
            let status = match thread_child.lock() {
                Ok(mut c) => reap_rg_child_after_stdout(&mut c, stopped_early),
                Err(_) => {
                    outcome
                        .error
                        .get_or_insert("dir search child handle poisoned".to_string());
                    None
                }
            };
            // rg exits 1 for "no matches"; a kill from cancel/early-stop ends
            // by signal (no exit code) and is not a failure either.
            if !stopped_early {
                if let Some(status) = status.filter(|s| s.code().is_some_and(|c| c != 0 && c != 1))
                {
                    outcome
                        .error
                        .get_or_insert(format!("dir search rg exited with status: {status:?}"));
                }
            }
            outcome
        })
        .map_err(|e| {
            if let Ok(mut c) = child.lock() {
                let _ = c.kill();
                let _ = c.wait();
            }
            format!("dir search thread spawn failed: {e}")
        })?;

    Ok(Some(DirSearch { child, join }))
}
