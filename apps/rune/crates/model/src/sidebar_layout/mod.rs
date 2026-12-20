//! The Rail's shared layout (issue #2957): the `sidebar/layout` record every
//! device of a host reads and writes with compare-and-set, and the pure
//! functions over it. Port of `src/renderer/lib/sidebar-layout/` and
//! `src/shared/types/sidebar-layout.types.ts`; the `sidebar-layout` store
//! vectors pin both to the same output.
//!
//! Keys are ASCII digits, so bytes and UTF-16 code units order them alike. Ids
//! are any string: they break ties by UTF-16 code units (`cmp_ids`), the order
//! TypeScript compares strings in, which differs from byte order past U+FFFF.

pub mod filter;
pub mod ops;
pub mod order_key;
mod parse;
pub mod view;
pub mod view_options;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use ops::{Op, apply};
pub use order_key::{implied_key, is_order_key, key_between, spread_keys};
pub use parse::{is_supported, parse};
pub use view::{
    ArrangedGroup, Arrangement, Chat, ChatLayout, DropBounds, FolderRows, GroupRows, Live, PrefsGroup, ProjectLayout,
    StoreGroup, arrangement_from_groups, chat_drop_bounds, chat_move_blocks, chat_sort_key, from_project_prefs,
    is_project_expanded, layout_chats, layout_projects, ordered_chat_ids, plan_chat_move, plan_chat_pin, plan_chat_place,
    project_arrangement, prune,
};

/// The one id no table holds (`RESERVED_ID` in `parse.ts`).
pub const RESERVED_ID: &str = "__proto__";

/// The store key, a `shared/cas` scope key (`KEY_SCOPES` in `persistence.types.ts`).
pub const STORE_KEY: &str = "sidebar/layout";

/// `SidebarLayoutRecord`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub version: u8,
    pub groups: BTreeMap<String, GroupEntry>,
    pub projects: BTreeMap<String, ProjectEntry>,
    pub folders: BTreeMap<String, FolderEntry>,
    pub chats: BTreeMap<String, ChatEntry>,
    pub sections: BTreeMap<String, SectionEntry>,
    pub focus_mode: bool,
    /// The rail's view options (`view_options`); absent at their defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<view_options::View>,
}

impl Default for Layout {
    /// `emptySidebarLayout`: nothing placed, focus mode on.
    fn default() -> Self {
        Self {
            version: 1,
            groups: BTreeMap::new(),
            projects: BTreeMap::new(),
            folders: BTreeMap::new(),
            chats: BTreeMap::new(),
            sections: BTreeMap::new(),
            focus_mode: true,
            view: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEntry {
    /// `None` lists the project with the ungrouped ones.
    pub group_id: Option<String>,
    /// `None`: the entry holds only a fold, and the project lists with the unplaced ones, in the
    /// host's order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderEntry {
    pub project_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    /// The manual place inside the folder (`folderKey`), apart from `order_key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_key: Option<String>,
    /// Epoch ms. Written as `JSON.stringify` writes the number (`…787`, not `…787.0`): the host
    /// compares a `shared/cas` write's `expected` with the record, and React sends back what it
    /// parsed.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "js_number")]
    pub archived_at: Option<f64>,
}

impl ChatEntry {
    /// Holds nothing: the layout drops it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pin_key.is_none()
            && self.order_key.is_none()
            && self.folder_id.is_none()
            && self.folder_key.is_none()
            && self.archived_at.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_all: Option<bool>,
}

/// `value` as `JSON.stringify` prints a number: a whole one as an integer.
#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // serde's `serialize_with` shape
fn js_number<S: serde::Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    match *value {
        #[allow(clippy::cast_possible_truncation)] // whole and within ±2^53: exact
        Some(at) if at.fract() == 0.0 && at.abs() <= MAX_SAFE => serializer.serialize_i64(at as i64),
        Some(at) => serializer.serialize_f64(at),
        None => serializer.serialize_none(),
    }
}

/// An entry with an order key.
pub(crate) trait Keyed {
    fn key(&self) -> &str;
    /// Whether the entry has a place among its siblings (a project entry with only a fold has none).
    fn placed(&self) -> bool {
        true
    }
}

impl Keyed for GroupEntry {
    fn key(&self) -> &str {
        &self.key
    }
}

impl Keyed for ProjectEntry {
    fn key(&self) -> &str {
        self.key.as_deref().unwrap_or_default()
    }

    fn placed(&self) -> bool {
        self.key.is_some()
    }
}

impl Keyed for FolderEntry {
    fn key(&self) -> &str {
        &self.key
    }
}

/// Ids in TypeScript's string order: by UTF-16 code unit.
pub(crate) fn cmp_ids(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `sortByKey`: the entries `keep` admits, by key then id.
pub(crate) fn sort_by_key<'a, T: Keyed>(
    entries: &'a BTreeMap<String, T>,
    keep: impl Fn(&T) -> bool,
) -> Vec<(&'a str, &'a T)> {
    let mut sorted: Vec<(&str, &T)> = entries
        .iter()
        .filter(|(_, entry)| entry.placed() && keep(entry))
        .map(|(id, entry)| (id.as_str(), entry))
        .collect();
    sorted.sort_by(|(a_id, a), (b_id, b)| a.key().cmp(b.key()).then_with(|| cmp_ids(a_id, b_id)));
    sorted
}

#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod tests;
