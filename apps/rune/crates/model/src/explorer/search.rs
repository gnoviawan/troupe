//! The explorer's search (`use-explorer-search.ts` with the store's `searchInRoot`): the field's
//! query, debounced, runs a content search and a file-name search over the project folder;
//! their answers fill the Content and Files tabs of the results.
//!
//! The host answers each in one go (`POST /search/content`, `GET /search/file-names`), the
//! routes React's web build uses for file names; an answer for an older query is dropped.

use std::collections::BTreeSet;

use serde_json::Value;

/// A query this short shows a hint and searches nothing.
pub const MIN_QUERY: usize = 2;
/// Matches a content result shows before "Show N more".
pub const FOLDED_MATCHES: usize = 3;

/// The debounce before a query runs: shorter once it is three characters or more.
#[must_use]
pub fn debounce_ms(query: &str) -> f64 {
    if query.trim().chars().count() >= 3 { 90.0 } else { 180.0 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub text: String,
}

/// One file's content matches (`FileSearchResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHits {
    pub path: String,
    pub matches: Vec<Match>,
}

/// A `POST /search/content` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub results: Vec<FileHits>,
    pub truncated: bool,
    pub scanned: usize,
    pub failed: usize,
}

impl Content {
    #[must_use]
    pub fn parse(value: &Value) -> Option<Content> {
        let results = value
            .get("results")?
            .as_array()?
            .iter()
            .filter_map(|r| {
                let matches = r
                    .get("matches")?
                    .as_array()?
                    .iter()
                    .filter_map(|m| {
                        Some(Match {
                            line: usize::try_from(m.get("lineNumber")?.as_u64()?).ok()?,
                            text: m.get("lineText")?.as_str()?.to_owned(),
                        })
                    })
                    .collect();
                Some(FileHits { path: r.get("filePath")?.as_str()?.to_owned(), matches })
            })
            .collect();
        let count = |k: &str| value.get(k).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
        Some(Content {
            results,
            truncated: value.get("truncated").and_then(Value::as_bool).unwrap_or(false),
            scanned: count("scannedFiles"),
            failed: count("failedFiles"),
        })
    }
}

/// A `GET /search/file-names` answer: the matching files (not folders) under `root`, made
/// absolute, and whether the walk stopped early.
#[must_use]
pub fn parse_file_names(root: &str, value: &Value) -> Option<(Vec<String>, bool)> {
    let root = root.trim_end_matches(['/', '\\']);
    // A Windows root (backslashes only) joins its results with backslashes too, so they name
    // the same files the tree and the editor tabs do.
    let windows = root.contains('\\') && !root.contains('/');
    let files = value
        .get("files")?
        .as_array()?
        .iter()
        .filter(|f| f.get("kind").and_then(Value::as_str) != Some("dir"))
        .filter_map(|f| {
            let relative = f.get("path")?.as_str()?;
            Some(if windows { format!("{root}\\{}", relative.replace('/', "\\")) } else { format!("{root}/{relative}") })
        })
        .collect();
    Some((files, value.get("truncated").and_then(Value::as_bool).unwrap_or(false)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Content,
    Files,
}

/// A search the app sends to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Content { id: u64, root: String, query: String },
    FileNames { id: u64, root: String, query: String },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub query: String,
    /// When the typed query runs (ms since the epoch).
    pub due: Option<f64>,
    /// The latest request's id; older answers are dropped.
    pub id: u64,
    /// The folder the latest request searched; an answer for another is dropped.
    pub root: Option<String>,
    pub results: Vec<FileHits>,
    /// `None` until the file-name answer for the current request lands.
    pub files: Option<Vec<String>>,
    pub content_pending: bool,
    pub files_pending: bool,
    pub error: Option<String>,
    pub truncated: bool,
    pub scanned: usize,
    pub failed: usize,
    /// The query whose content answer landed last.
    pub completed: String,
    pub tab: Tab,
    /// The user picked a tab: it no longer follows the results.
    pub picked_tab: bool,
    /// Content results showing all their matches.
    pub expanded: BTreeSet<String>,
    /// The match row opened last: (file, line, index).
    pub active: Option<(String, usize, usize)>,
}

impl Search {
    #[must_use]
    pub fn trimmed(&self) -> &str {
        self.query.trim()
    }

    /// The field holds a query.
    #[must_use]
    pub fn is_active(&self) -> bool {
        !self.trimmed().is_empty()
    }

    #[must_use]
    pub fn too_short(&self) -> bool {
        self.is_active() && self.trimmed().chars().count() < MIN_QUERY
    }

    #[must_use]
    pub fn loading(&self) -> bool {
        self.content_pending || self.files_pending
    }

    #[must_use]
    pub fn current(&self) -> bool {
        self.completed == self.trimmed()
    }

    /// The tree shows (beside the status) while there is no query, it is too short, or the
    /// first answer for it is on its way.
    #[must_use]
    pub fn shows_tree(&self) -> bool {
        !self.is_active() || self.too_short() || (self.loading() && !self.current())
    }

    fn any_results(&self) -> bool {
        !self.results.is_empty() || self.files.as_ref().is_some_and(|f| !f.is_empty())
    }

    /// Nothing matched the finished query.
    #[must_use]
    pub fn empty(&self) -> bool {
        self.trimmed().chars().count() >= MIN_QUERY && self.current() && !self.loading() && self.error.is_none() && !self.any_results()
    }

    /// The status block's title and hint, when it shows.
    #[must_use]
    pub fn status(&self) -> Option<(String, String)> {
        let q = self.trimmed();
        let partial = self.error.is_some() && self.any_results();
        let shows = self.loading() || self.error.is_some() || self.too_short() || self.empty() || !self.current();
        if !shows {
            return None;
        }
        let title = if self.loading() {
            format!("Searching for \u{201c}{q}\u{201d}\u{2026}")
        } else if partial {
            format!("Partial results for \u{201c}{q}\u{201d}")
        } else if self.error.is_some() {
            "Search unavailable".to_owned()
        } else if self.too_short() {
            "Keep typing to start searching".to_owned()
        } else if self.empty() {
            format!("No matches for \u{201c}{q}\u{201d}")
        } else {
            format!("Updating results for \u{201c}{q}\u{201d}\u{2026}")
        };
        let hint = match &self.error {
            Some(e) if partial => format!("{e} Showing the matches that were found before the search stopped."),
            Some(e) => e.clone(),
            None if self.too_short() => "Type at least 2 characters to search file names and content.".to_owned(),
            None if self.empty() => "Try a different term or a shorter phrase to broaden the search.".to_owned(),
            None => "Finishing the latest search before showing refreshed matches.".to_owned(),
        };
        Some((title, hint))
    }

    /// The note under the results when the search stopped early or skipped files.
    #[must_use]
    pub fn note(&self) -> Option<String> {
        if !self.truncated && self.failed == 0 {
            return None;
        }
        let mut out = if self.truncated {
            "Results were truncated for performance.".to_owned()
        } else {
            "Some files could not be fully searched.".to_owned()
        };
        if self.failed > 0 {
            out.push_str(&format!(" {} file{} skipped.", self.failed, if self.failed == 1 { " was" } else { "s were" }));
        }
        if self.scanned > 0 {
            out.push_str(&format!(" Scanned {} file{}.", self.scanned, if self.scanned == 1 { "" } else { "s" }));
        }
        Some(out)
    }

    /// The field changed: the query runs after the debounce.
    pub fn set_query(&mut self, query: String, now: f64) {
        if query == self.query {
            return;
        }
        self.due = Some(now + debounce_ms(&query));
        self.query = query;
    }

    /// The field's clear button (`resetSearch`).
    pub fn clear(&mut self) {
        *self = Search { id: self.id, ..Search::default() };
    }

    /// Runs the query once its debounce is over; returns the requests to send.
    pub fn tick(&mut self, root: Option<&str>, now: f64) -> Vec<Request> {
        if self.due.is_none_or(|due| now < due) {
            return Vec::new();
        }
        self.due = None;
        self.id += 1;
        self.root = root.map(str::to_owned);
        let query = self.trimmed().to_owned();
        let Some(root) = root else {
            self.content_pending = false;
            self.files_pending = false;
            self.error = Some("No project selected".into());
            return Vec::new();
        };
        if query.chars().count() < MIN_QUERY {
            *self = Search { query: self.query.clone(), id: self.id, root: self.root.clone(), tab: self.tab, picked_tab: self.picked_tab, ..Search::default() };
            return Vec::new();
        }
        // A longer query of the last one narrows its results while the new answer comes.
        let lower = query.to_lowercase();
        if !self.completed.is_empty() && lower.starts_with(&self.completed.to_lowercase()) && !self.results.is_empty() {
            for file in &mut self.results {
                file.matches.retain(|m| m.text.to_lowercase().contains(&lower));
            }
            self.results.retain(|f| !f.matches.is_empty());
        } else {
            self.results.clear();
        }
        self.files = None;
        self.content_pending = true;
        self.files_pending = true;
        self.error = None;
        self.truncated = false;
        self.scanned = 0;
        self.failed = 0;
        vec![
            Request::Content { id: self.id, root: root.to_owned(), query: query.clone() },
            Request::FileNames { id: self.id, root: root.to_owned(), query },
        ]
    }

    /// The answers still out will never come: the query runs again on the next [`Self::tick`].
    /// Returns whether any was out.
    pub fn rerun_lost(&mut self, now: f64) -> bool {
        let lost = self.loading();
        if lost && self.due.is_none() {
            self.due = Some(now);
        }
        lost
    }

    /// Whether an answer for request `id` over `root` is for the latest request.
    fn latest(&self, id: u64, root: &str) -> bool {
        id == self.id && self.root.as_deref() == Some(root)
    }

    pub fn content_done(&mut self, id: u64, root: &str, result: Result<Content, String>) {
        if !self.latest(id, root) || !self.content_pending {
            return;
        }
        self.content_pending = false;
        match result {
            Ok(content) => {
                self.results = content.results;
                self.truncated |= content.truncated;
                self.scanned = content.scanned;
                self.failed = content.failed;
            }
            Err(e) => {
                self.results.clear();
                self.error = Some(e);
            }
        }
        self.completed = self.trimmed().to_owned();
        self.follow_tab();
    }

    pub fn files_done(&mut self, id: u64, root: &str, result: Result<(Vec<String>, bool), String>) {
        if !self.latest(id, root) || !self.files_pending {
            return;
        }
        self.files_pending = false;
        match result {
            Ok((files, truncated)) => {
                self.files = Some(files);
                self.truncated |= truncated;
            }
            Err(e) => {
                self.files = Some(Vec::new());
                self.error.get_or_insert(e);
            }
        }
        self.follow_tab();
    }

    /// Until the user picks one, the tab follows whichever kind found something.
    fn follow_tab(&mut self) {
        if self.picked_tab || self.loading() {
            return;
        }
        let files = self.files.as_ref().map_or(0, Vec::len);
        match self.tab {
            Tab::Content if self.results.is_empty() && files > 0 => self.tab = Tab::Files,
            Tab::Files if files == 0 && !self.results.is_empty() => self.tab = Tab::Content,
            _ => {}
        }
    }

    pub fn pick_tab(&mut self, tab: Tab) {
        self.picked_tab = true;
        self.tab = tab;
    }

    pub fn toggle_expanded(&mut self, path: &str) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_owned());
        }
    }
}

/// The match spans of `query` in `line`, case-insensitively (`HighlightedLine`), as byte
/// ranges of `line`.
#[must_use]
pub fn highlights(line: &str, query: &str) -> Vec<(usize, usize)> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let (lower_line, lower_q) = (line.to_lowercase(), q.to_lowercase());
    // Lowercasing can change byte lengths outside ASCII; only trust a same-length mapping.
    if lower_line.len() != line.len() {
        return line.match_indices(q).map(|(i, m)| (i, i + m.len())).collect();
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lower_line[from..].find(&lower_q) {
        let start = from + i;
        let end = start + lower_q.len();
        if !line.is_char_boundary(start) || !line.is_char_boundary(end) {
            break;
        }
        out.push((start, end));
        from = end;
    }
    out
}

/// A result's file name and its folder relative to `root` (`splitFilePath`).
#[must_use]
pub fn split_path<'a>(path: &'a str, root: &str) -> (&'a str, &'a str) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let root = root.trim_end_matches(['/', '\\']);
    let relative = path.strip_prefix(root).map_or(path, |r| r.trim_start_matches(['/', '\\']));
    let folder = relative.rfind(['/', '\\']).map_or("", |i| &relative[..i]);
    (name, folder)
}
