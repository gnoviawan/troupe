//! Fuzzy ranking for the filename search's file and folder passes. rg globs the query as a
//! subsequence, so the walk finds every name the query could fuzzy-match; each candidate is
//! then scored with cmdk's command-score (`troupe_fuzzy`), the matcher the composer menus and
//! the command palette use, and the best names fill the caps. Shared by the desktop stream and
//! `GET /search/file-names`.

use super::search::{rank_search_hits, SearchFileHit};
use troupe_fuzzy::command_score;

/// rg lines one pass reads before it stops. Ranking needs the whole walk, which is cheap on a
/// normal project (this repo: ~7k files, 30-40 ms for a full walk); the bound keeps memory and
/// time flat on a huge tree such as `node_modules` under `include_ignored`. Reaching it marks
/// the result truncated.
pub(crate) const CANDIDATE_POOL: usize = 20_000;

/// The query as a glob subsequence (`usechat` becomes `u*s*e*c*h*a*t`), each character
/// escaped so glob metacharacters match literally. Spaces and dashes are left out: the scorer
/// reads either as a word break that matches the other, so the glob must not demand the
/// literal character. A `/` may stand for several folders (`chat/use` finds
/// `chat/foo/use.ts`, which the path scorer accepts), so it becomes `/**/`.
pub(crate) fn subsequence_glob(query: &str) -> String {
    let mut glob = String::with_capacity(query.len() * 3);
    let mut after_folder = false;
    for ch in query.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        if ch == '/' {
            glob.push_str(if glob.is_empty() { "/**/*" } else { "*/**/*" });
            after_folder = true;
            continue;
        }
        if !glob.is_empty() && !after_folder {
            glob.push('*');
        }
        after_folder = false;
        if matches!(ch, '*' | '?' | '[' | ']' | '{' | '}' | '\\') {
            glob.push('\\');
        }
        glob.push(ch);
    }
    glob
}

/// What a hit is scored on: its own file or folder name, or its whole root-relative path when
/// the query spans folders (`chat/use`).
fn match_target<'a>(path: &'a str, query: &str) -> &'a str {
    if query.contains(['/', '\\']) {
        return path;
    }
    path.rsplit('/').next().unwrap_or(path)
}

/// One pass's matches with their scores, bucketed as `rank_search_hits` orders them.
pub(crate) struct ScoredHits {
    query: String,
    non_ignored: Vec<(f64, SearchFileHit)>,
    ignored: Vec<(f64, SearchFileHit)>,
}

impl ScoredHits {
    pub(crate) fn new(query: &str) -> Self {
        Self {
            query: query.to_string(),
            non_ignored: Vec::new(),
            ignored: Vec::new(),
        }
    }

    /// Keeps `hit` when its name scores above 0 against the query.
    pub(crate) fn push(&mut self, hit: SearchFileHit) {
        let score = command_score(match_target(&hit.path, &self.query), &self.query, &[]);
        if score <= 0.0 {
            return;
        }
        if hit.ignored {
            self.ignored.push((score, hit));
        } else {
            self.non_ignored.push((score, hit));
        }
    }

    /// The best `cap` hits, non-ignored before ignored with at most `ignored_cap` ignored, and
    /// whether any match was left out.
    pub(crate) fn rank(self, cap: usize, ignored_cap: usize) -> (Vec<SearchFileHit>, bool) {
        let matched = self.non_ignored.len() + self.ignored.len();
        let hits = rank_search_hits(
            best_first(self.non_ignored, cap),
            best_first(self.ignored, ignored_cap),
            cap,
        );
        let left_out = hits.len() < matched;
        (hits, left_out)
    }
}

/// Highest score first; ties go to the shallower path, then the path itself, so the order never
/// depends on rg's parallel walk.
fn best_first(mut scored: Vec<(f64, SearchFileHit)>, cap: usize) -> Vec<SearchFileHit> {
    let depth = |path: &str| path.matches('/').count();
    scored.sort_by(|(a, x), (b, y)| {
        b.total_cmp(a)
            .then_with(|| depth(x.path.as_str()).cmp(&depth(y.path.as_str())))
            .then_with(|| x.path.cmp(&y.path))
    });
    scored.into_iter().take(cap).map(|(_, hit)| hit).collect()
}
