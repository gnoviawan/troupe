//! The rail's inline filter (`rail-filter.tsx`, issue #2957): a field under the Projects header
//! that narrows the project list to the projects, groups, folders and chats whose name matches.
//! While it filters, a project kept for some of its chats lists only those, unfolded and in full;
//! the saved folds are left as they are. Escape clears and closes it.

use std::collections::BTreeMap;

use model::sidebar_layout::filter::{self, FilterChat, FilterFolder, FilterHit, FilterProject};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, text, text_input};
use theme::Tokens;
use ui::overlay::FieldMenu as _;
use ui::type_::sans;

use crate::State;
use crate::rail_live::RailIndex;

/// The key of the filter field.
pub const FILTER_FIELD: &str = "rail-filter-field";

/// The key of the Projects header's filter toggle.
pub const FILTER_TOGGLE: &str = "rail-filter-toggle";

/// `railFilterHits`: what the open filter keeps, by project id; `None` while it is off (closed,
/// or a blank query). Each project is read as the rail lists it.
pub(crate) fn hits(ix: &RailIndex) -> Option<BTreeMap<String, FilterHit>> {
    let s = ix.s;
    let query = filter::normalize(&s.rail.filter.as_ref()?.text);
    if query.is_empty() {
        return None;
    }
    let layout = s.session.sidebar.shown();
    let store = &s.session.projects.store;
    let mut hits = BTreeMap::new();
    for project in store.projects.iter().filter(|p| p.is_archived != Some(true)) {
        let chats = ix
            .project_chats(project)
            .iter()
            .map(|chat| {
                let folder = layout
                    .and_then(|l| l.chats.get(&chat.session_id).and_then(|e| e.folder_id.as_ref()).and_then(|f| l.folders.get(f)))
                    .filter(|f| f.project_id == project.id);
                FilterChat {
                    id: chat.session_id.clone(),
                    title: chat.label().to_owned(),
                    folder_name: folder.map(|f| f.name.clone()),
                }
            })
            .collect();
        let group_name = store.groups.iter().find(|g| g.project_ids.contains(&project.id)).map(|g| g.name.clone());
        let folders = layout
            .map(|l| {
                model::sidebar_layout::layout_chats(l, &project.id, &[])
                    .folders
                    .into_iter()
                    .filter_map(|f| l.folders.get(&f.id).map(|entry| FilterFolder { id: f.id, name: entry.name.clone() }))
                    .collect()
            })
            .unwrap_or_default();
        let read = FilterProject { name: project.name.clone(), group_name, chats, folders };
        if let Some(hit) = filter::matches(&query, &read) {
            hits.insert(project.id.clone(), hit);
        }
    }
    Some(hits)
}

/// `RailFilterField`: the field, and "No matches" when the query keeps nothing.
pub(crate) fn field(t: &Tokens, edit: &TextEdit, matches: Option<usize>) -> El {
    let c = &t.colors;
    let input = text_input(edit, sans(12.0, 400.0, 16.0))
        .single_line()
        .align_y(rune::Align::Center)
        .key(FILTER_FIELD)
        .label("Filter projects and chats")
        .placeholder("Filter projects and chats".to_owned(), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .h(30.0)
        .px(8.0)
        .radius(6.0)
        .fill(c.background)
        .border(1.0, c.border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
        .on_edit_menu(|s: &mut State| s.rail.filter.get_or_insert_with(TextEdit::default))
        .pr(28.0)
        .on_input_key(|s: &mut State, key: &KeyEvent, tx: &mut Tx| {
            if matches!(key.key, Key::Escape) {
                s.close_rail_filter_to_toggle(tx);
                return true;
            }
            false
        });
    let close = ui::quiet_icon_button(t, &theme::icons::X, "Close the filter", 20.0, 12.0)
        .key("rail-filter-close")
        .pin(None, Some(5.0), Some(6.0), None)
        .on_press(|s: &mut State, tx: &mut Tx| s.close_rail_filter_to_toggle(tx));
    let mut out = col().key("rail-filter").w_full().px(12.0).pb(6.0).gap(4.0).child(col().w_full().child(input).child(close));
    if matches == Some(0) {
        out = out.child(
            text("No matches")
                .key("rail-filter-empty")
                .role("status")
                .font(sans(12.0, 400.0, 16.0))
                .color(c.muted_foreground)
                .px(8.0)
                .pt(4.0),
        );
    }
    out
}

impl State {
    /// The Projects header's filter button: open it (empty, focused) or close it.
    pub(crate) fn toggle_rail_filter(&mut self, tx: &mut Tx) {
        if self.rail.filter.is_some() {
            self.close_rail_filter();
            return;
        }
        log::info!("[rail] filter open");
        self.rail.filter = Some(TextEdit::default());
        tx.focus_when_shown(FILTER_FIELD, false);
    }

    /// Clear and close the filter (Escape in its field, or its button).
    pub(crate) fn close_rail_filter(&mut self) {
        if self.rail.filter.take().is_some() {
            log::info!("[rail] filter closed");
        }
    }

    /// Close the filter from its field (Escape, or its close button) and put focus back on the
    /// toggle: the field goes, and focus would go with it.
    pub(crate) fn close_rail_filter_to_toggle(&mut self, tx: &mut Tx) {
        self.close_rail_filter();
        tx.focus_when_shown(FILTER_TOGGLE, false);
    }

    /// Whether the filter narrows the rail now (open with a query).
    pub(crate) fn rail_filtering(&self) -> bool {
        self.rail.filter.as_ref().is_some_and(|f| !filter::normalize(&f.text).is_empty())
    }

    /// Whether the drawn rail lists what the filter keeps: the collapsed rail ignores it (and
    /// keeps the query for when the rail expands again).
    pub(crate) fn rail_filter_applied(&self) -> bool {
        self.rail_filtering() && !self.rail.collapsed_drawn.get()
    }
}

#[cfg(test)]
#[path = "rail_filter_tests.rs"]
mod tests;
