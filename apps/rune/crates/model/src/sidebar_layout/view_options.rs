//! The Rail's view options (sort and status filter) on the shared layout's `view` field, and the
//! pure orders they give. Port of `src/renderer/lib/sidebar-layout/view-options.ts`, pinned by
//! the `sidebar-layout` store vectors.

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::view::ChatLayout;
use super::{Layout, cmp_ids};

/// `SidebarProjectSort`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectSort {
    #[default]
    Manual,
    Activity,
    Name,
}

/// `SidebarChatSort`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatSort {
    #[default]
    Activity,
    Created,
    Name,
}

/// `SidebarShow`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Show {
    #[default]
    All,
    NeedsYou,
    Running,
    Unread,
}

/// `SidebarView`: only the options that differ from their default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_sort: Option<ProjectSort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_sort: Option<ChatSort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<Show>,
}

/// `RailView`: every view option with its value, the layout's or the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RailView {
    pub project_sort: ProjectSort,
    pub chat_sort: ChatSort,
    pub show: Show,
}

impl RailView {
    /// `isDefaultRailView`: Reset to defaults has nothing to do.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `railView`.
#[must_use]
pub fn rail_view(layout: Option<&Layout>) -> RailView {
    let view = layout.and_then(|l| l.view.as_ref());
    RailView {
        project_sort: view.and_then(|v| v.project_sort).unwrap_or_default(),
        chat_sort: view.and_then(|v| v.chat_sort).unwrap_or_default(),
        show: view.and_then(|v| v.show).unwrap_or_default(),
    }
}

/// `nextSidebarView`: `view` with `changes` applied, a value at its default dropping its field.
/// `None` when nothing is left.
#[must_use]
pub fn next_view(view: Option<&View>, changes: &View) -> Option<View> {
    let next = View {
        project_sort: changes.project_sort.or_else(|| view.and_then(|v| v.project_sort)).filter(|s| *s != ProjectSort::default()),
        chat_sort: changes.chat_sort.or_else(|| view.and_then(|v| v.chat_sort)).filter(|s| *s != ChatSort::default()),
        show: changes.show.or_else(|| view.and_then(|v| v.show)).filter(|s| *s != Show::default()),
    };
    (next != View::default()).then_some(next)
}

/// The stored `view` field: a value this build does not know (a later build's) reads as the
/// default (`viewOf` in `parse.ts`).
pub(crate) fn parse_view(raw: Option<&Value>) -> Option<View> {
    let raw: &Map<String, Value> = raw?.as_object()?;
    let read = |field: &str| raw.get(field).cloned();
    let changes = View {
        project_sort: read("projectSort").and_then(|v| serde_json::from_value(v).ok()),
        chat_sort: read("chatSort").and_then(|v| serde_json::from_value(v).ok()),
        show: read("show").and_then(|v| serde_json::from_value(v).ok()),
    };
    next_view(None, &changes)
}

/// The rank `compare_names` gives a character's kind, as ICU's root collation orders them:
/// whitespace, punctuation and symbols, digits, then letters.
fn kind(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_ascii_digit() {
        2
    } else if c.is_alphanumeric() {
        3
    } else {
        1
    }
}

/// `compareNames`: case-insensitive, digit runs by their number (`chat 2` before `chat 10`;
/// `01` and `1` tie). React uses `Intl.Collator('en', { numeric: true, sensitivity: 'base' })`;
/// this gives the same order for ASCII names. Past ASCII it compares lower-cased code points
/// where ICU folds accents (`é` with `e`), and within punctuation it goes by code point.
#[must_use]
pub fn compare_names(left: &str, right: &str) -> Ordering {
    let a: Vec<char> = left.chars().flat_map(char::to_lowercase).collect();
    let b: Vec<char> = right.chars().flat_map(char::to_lowercase).collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let run = |s: &[char], mut at: usize| {
                let start = at;
                while at < s.len() && s[at].is_ascii_digit() {
                    at += 1;
                }
                let digits = &s[start..at];
                let first = digits.iter().position(|d| *d != '0').unwrap_or(digits.len());
                (digits[first..].to_vec(), at)
            };
            let (x, next_i) = run(&a, i);
            let (y, next_j) = run(&b, j);
            let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
            if order != Ordering::Equal {
                return order;
            }
            (i, j) = (next_i, next_j);
            continue;
        }
        let (x, y) = (a[i], b[j]);
        if x != y {
            return kind(x).cmp(&kind(y)).then_with(|| x.cmp(&y));
        }
        i += 1;
        j += 1;
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// `SortableProject`: one project as the project sort reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortableProject {
    pub id: String,
    pub name: String,
    /// Epoch ms of the newest activity of its chats (0: none).
    pub last_activity_at: f64,
}

/// `sortProjectIds`: Manual keeps the given order; Recent activity lists the newest first; Name
/// by [`compare_names`]. Ties keep the given order.
#[must_use]
pub fn sort_project_ids(projects: &[SortableProject], sort: ProjectSort) -> Vec<String> {
    let mut sorted: Vec<&SortableProject> = projects.iter().collect();
    match sort {
        ProjectSort::Manual => {}
        // A stable sort: ties keep the given order.
        ProjectSort::Activity => sorted.sort_by(|a, b| b.last_activity_at.total_cmp(&a.last_activity_at)),
        ProjectSort::Name => sorted.sort_by(|a, b| compare_names(&a.name, &b.name)),
    }
    sorted.into_iter().map(|p| p.id.clone()).collect()
}

/// `SortableChat`: one chat as the chat sort reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortableChat {
    pub id: String,
    pub title: String,
    /// Epoch ms the chat was created.
    pub created_at: f64,
}

/// `sortChatLayout`: the unpinned lists (each folder's and the rest) in `sort` order. Recent
/// activity leaves the layout's order; Created lists the newest first; Name by
/// [`compare_names`]. Ties go by id. Pinned and Archived keep their order.
#[must_use]
pub fn sort_chat_layout(mut chat_layout: ChatLayout, sort: ChatSort, chats: &[SortableChat]) -> ChatLayout {
    if sort == ChatSort::Activity {
        return chat_layout;
    }
    let info: HashMap<&str, &SortableChat> = chats.iter().map(|c| (c.id.as_str(), c)).collect();
    let created = |id: &str| info.get(id).map_or(0.0, |c| c.created_at);
    let title = |id: &str| info.get(id).map_or("", |c| c.title.as_str());
    let compare = |a: &String, b: &String| {
        let order = match sort {
            ChatSort::Created => created(b).total_cmp(&created(a)),
            _ => compare_names(title(a), title(b)),
        };
        order.then_with(|| cmp_ids(a, b))
    };
    for folder in &mut chat_layout.folders {
        folder.chat_ids.sort_by(compare);
    }
    chat_layout.recent.sort_by(compare);
    chat_layout
}

/// `holdOrder`: the rows of `previous` still listed stay where they were, and a new row goes in
/// at its place in `next` (under the nearest row `next` lists above it that is drawn).
#[must_use]
pub fn hold_order(previous: &[String], next: &[String]) -> Vec<String> {
    let mut out: Vec<String> = previous.iter().filter(|id| next.contains(id)).cloned().collect();
    for (at, id) in next.iter().enumerate() {
        if out.contains(id) {
            continue;
        }
        let anchor = next[..at].iter().rev().find_map(|above| out.iter().position(|o| o == above));
        out.insert(anchor.map_or(0, |a| a + 1), id.clone());
    }
    out
}

/// `RailChatState`: a chat's live state as its rail row shows it (`liveStateOf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatState {
    NeedsYou,
    Running,
    Done,
    Idle,
}

/// One chat as Show only reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShowChat {
    pub id: String,
    pub state: ChatState,
}

/// `matchRailShow`: the ids Show only `show` keeps, in order, the open chat always kept. `None`
/// while it shows all; empty when nothing matches.
#[must_use]
pub fn match_show(show: Show, chats: &[ShowChat], open_chat: Option<&str>) -> Option<Vec<String>> {
    let state = match show {
        Show::All => return None,
        Show::NeedsYou => ChatState::NeedsYou,
        Show::Running => ChatState::Running,
        Show::Unread => ChatState::Done,
    };
    Some(chats.iter().filter(|c| c.state == state || Some(c.id.as_str()) == open_chat).map(|c| c.id.clone()).collect())
}

#[cfg(test)]
#[path = "view_options_tests.rs"]
mod tests;
