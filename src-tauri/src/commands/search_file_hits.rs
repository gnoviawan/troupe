//! File pass of the @-mention / explorer filename search: drains one
//! `rg --files` stdout into ranked, capped, ignore-bucketed file hits. Shared
//! by the desktop `search_file_names_stream` command and the web
//! `GET /search/file-names` handler, so both transports produce the same hits.
//!
//! Hit paths are root-relative with forward slashes (the same contract as the
//! folder pass in `search_dirs`). rg echoes the absolute root it is given, so
//! each line is stripped of the root prefix before `path_is_ignored` sees it;
//! a root under a folder named like an ignored dir never taints its hits.

use super::search::{path_is_ignored, SearchFileHit};
use super::search_dirs::relativize_rg_line;
use super::search_rank::{ScoredHits, CANDIDATE_POOL};
use std::io::BufRead;

/// Maximum file hits per search.
pub(crate) const MAX_FILE_HITS: usize = 100;
/// Maximum ignored file hits kept under `include_ignored` (ADR 0003).
const IGNORED_FILE_CAP: usize = 20;

/// Outcome of one file walk.
pub(crate) struct FileHitWalk {
    /// Best match first: non-ignored hits, then ignored ones.
    pub hits: Vec<SearchFileHit>,
    /// Matches were left out: more than the caps hold, or the walk reached
    /// [`CANDIDATE_POOL`].
    pub truncated: bool,
    pub stream_error: Option<String>,
    /// The walk stopped before EOF: kill rg before reaping.
    pub stopped_early: bool,
    /// rg lines that were not under the search root and were skipped.
    pub skipped_lines: usize,
}

/// Drain rg `--files` lines (up to [`CANDIDATE_POOL`]) and rank the file
/// names that fuzzy-match `query`.
pub(crate) fn collect_file_hits<R: BufRead>(
    reader: R,
    root_prefix: &str,
    query: &str,
    include_ignored: bool,
) -> FileHitWalk {
    let mut scored = ScoredHits::new(query);
    let mut read: usize = 0;
    let mut pool_full = false;
    let mut stream_error: Option<String> = None;
    let mut skipped_lines: usize = 0;

    // A manual loop records the first I/O error that `map_while(Result::ok)`
    // would swallow.
    let mut lines = reader.lines();
    loop {
        let line = match lines.next() {
            Some(Ok(line)) => line,
            Some(Err(e)) => {
                stream_error = Some(format!("stdout read error: {e}"));
                break;
            }
            None => break,
        };
        if read == CANDIDATE_POOL {
            pool_full = true;
            break;
        }
        read += 1;
        let Some(path) = relativize_rg_line(&line, root_prefix) else {
            skipped_lines += 1;
            continue;
        };
        let ignored = include_ignored && path_is_ignored(&path);
        scored.push(SearchFileHit {
            path,
            ignored,
            kind: None,
        });
    }

    let (hits, left_out) = scored.rank(MAX_FILE_HITS, IGNORED_FILE_CAP);
    FileHitWalk {
        hits,
        truncated: left_out || pool_full,
        stream_error,
        stopped_early: pool_full,
        skipped_lines,
    }
}
