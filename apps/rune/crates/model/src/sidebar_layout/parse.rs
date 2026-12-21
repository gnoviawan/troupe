//! `parseSidebarLayout`: the stored value as a layout, every field checked.
//! Port of `src/renderer/lib/sidebar-layout/parse.ts`.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::order_key::is_order_key;
use super::{ChatEntry, FolderEntry, GroupEntry, Layout, ProjectEntry, SectionEntry};

fn key(raw: &Map<String, Value>, field: &str) -> Option<String> {
    raw.get(field).and_then(Value::as_str).filter(|k| is_order_key(k)).map(str::to_string)
}

fn text(raw: &Map<String, Value>, field: &str) -> Option<String> {
    raw.get(field).and_then(Value::as_str).map(str::to_string)
}

fn flag(raw: &Map<String, Value>, field: &str) -> Option<bool> {
    raw.get(field).and_then(Value::as_bool)
}

fn table<T>(value: Option<&Value>, read: impl Fn(&Map<String, Value>) -> Option<T>) -> BTreeMap<String, T> {
    let Some(Value::Object(entries)) = value else { return BTreeMap::new() };
    entries
        .iter()
        // `__proto__` is no id (`parse.ts` drops it: in JavaScript it would set the table's prototype).
        .filter(|(id, _)| !id.is_empty() && id.as_str() != super::RESERVED_ID)
        .filter_map(|(id, raw)| raw.as_object().and_then(&read).map(|entry| (id.clone(), entry)))
        .collect()
}

fn group(raw: &Map<String, Value>) -> Option<GroupEntry> {
    Some(GroupEntry {
        name: text(raw, "name")?,
        color: text(raw, "color"),
        key: key(raw, "key")?,
        collapsed: flag(raw, "collapsed"),
    })
}

fn project(raw: &Map<String, Value>) -> Option<ProjectEntry> {
    let collapsed = flag(raw, "collapsed");
    // With no key the entry holds only a fold (`FoldProjects` on an unplaced project).
    let Some(key) = key(raw, "key") else {
        return collapsed.map(|_| ProjectEntry { group_id: None, key: None, collapsed });
    };
    Some(ProjectEntry { group_id: text(raw, "groupId").filter(|g| !g.is_empty()), key: Some(key), collapsed })
}

fn folder(raw: &Map<String, Value>) -> Option<FolderEntry> {
    let project_id = text(raw, "projectId").filter(|p| !p.is_empty())?;
    Some(FolderEntry {
        project_id,
        name: text(raw, "name")?,
        color: text(raw, "color"),
        key: key(raw, "key")?,
        collapsed: flag(raw, "collapsed"),
    })
}

fn chat(raw: &Map<String, Value>) -> Option<ChatEntry> {
    let entry = ChatEntry {
        pin_key: key(raw, "pinKey"),
        order_key: key(raw, "orderKey"),
        folder_id: text(raw, "folderId").filter(|f| !f.is_empty()),
        folder_key: key(raw, "folderKey"),
        archived_at: raw.get("archivedAt").and_then(Value::as_f64).filter(|at| at.is_finite()),
    };
    (!entry.is_empty()).then_some(entry)
}

fn section(raw: &Map<String, Value>) -> Option<SectionEntry> {
    let entry = SectionEntry { collapsed: flag(raw, "collapsed"), show_all: flag(raw, "showAll") };
    (entry != SectionEntry::default()).then_some(entry)
}

/// Whether `value` is a record this build can read (`isSupportedSidebarLayout`): a version-1
/// object. Another value under the key (a later version) is left alone, never written over.
#[must_use]
pub fn is_supported(value: &Value) -> bool {
    value.as_object().is_some_and(|raw| raw.get("version").and_then(Value::as_f64) == Some(1.0))
}

/// Anything that is not a version-1 record reads as an empty layout; an entry
/// without a valid key or name is dropped, an invalid optional field left out.
#[must_use]
pub fn parse(value: &Value) -> Layout {
    let Some(raw) = value.as_object().filter(|raw| raw.get("version").and_then(Value::as_f64) == Some(1.0)) else {
        return Layout::default();
    };
    Layout {
        version: 1,
        groups: table(raw.get("groups"), group),
        projects: table(raw.get("projects"), project),
        folders: table(raw.get("folders"), folder),
        chats: table(raw.get("chats"), chat),
        sections: table(raw.get("sections"), section),
        focus_mode: flag(raw, "focusMode").unwrap_or(true),
        view: super::view_options::parse_view(raw.get("view")),
    }
}
