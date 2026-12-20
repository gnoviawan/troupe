//! The Rail's inline filter (issue #2957): which projects and chats a query keeps. Port of
//! `src/renderer/lib/sidebar-layout/filter.ts`, pinned by the `sidebar-layout` store vectors.

use serde::{Deserialize, Serialize};

/// One chat as the filter reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterChat {
    pub id: String,
    pub title: String,
    pub folder_name: Option<String>,
}

/// One chat folder as the filter reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterFolder {
    pub id: String,
    pub name: String,
}

/// `RailFilterProject`: one project as the filter reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterProject {
    pub name: String,
    pub group_name: Option<String>,
    pub chats: Vec<FilterChat>,
    /// Its chat folders, empty ones included: a folder's name matches on its own.
    pub folders: Vec<FilterFolder>,
}

/// `RailFilterHit`: what the filter keeps of a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterHit {
    /// The project's or its group's name matched: the project lists as it is.
    pub all: bool,
    /// The chats whose title, or whose folder's name, matched, in the given order.
    pub chat_ids: Vec<String>,
    /// The folders whose name matched, in the given order, so an empty one still shows.
    pub folder_ids: Vec<String>,
}

/// `normalizeRailFilter`: trimmed and lower-cased; empty is no filter.
#[must_use]
pub fn normalize(query: &str) -> String {
    query.trim_matches(js_whitespace).to_lowercase()
}

/// What JavaScript's `String.prototype.trim` strips, so both clients read a query alike. It is
/// Unicode `White_Space` (Rust's `char::is_whitespace`) less U+0085, plus U+FEFF.
fn js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// `matchRailFilter`: what `query` (normalized) keeps of `project`, `None` when nothing of it
/// matches. A case-insensitive substring of a name or title.
#[must_use]
pub fn matches(query: &str, project: &FilterProject) -> Option<FilterHit> {
    let has = |text: Option<&str>| text.is_some_and(|text| text.to_lowercase().contains(query));
    let all = has(Some(&project.name)) || has(project.group_name.as_deref());
    let chat_ids: Vec<String> = project
        .chats
        .iter()
        .filter(|chat| has(Some(&chat.title)) || has(chat.folder_name.as_deref()))
        .map(|chat| chat.id.clone())
        .collect();
    let folder_ids: Vec<String> =
        project.folders.iter().filter(|folder| has(Some(&folder.name))).map(|folder| folder.id.clone()).collect();
    (all || !chat_ids.is_empty() || !folder_ids.is_empty()).then_some(FilterHit { all, chat_ids, folder_ids })
}

#[cfg(test)]
#[path = "filter_props_tests.rs"]
mod props_tests;
