//! The rail lists' cache stamp: everything the cached project and chat lists
//! (`rail_view::lists`) read, folded into the `u64` their region is keyed by. Large
//! collections come in as revisions or as fingerprints of only the fields the rail reads;
//! small values are hashed whole. An input missing here is a stale rail, so every read the
//! lists make must have a line below.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use client::link::Status;
use serde_json::Value;
use theme::Tokens;

use crate::State;

/// The index row fields the rail reads: the fold's edge, a row's agents, the parent and its
/// title, the agent config an icon resolves through, and a needs-you chat's project.
const INDEX_FIELDS: [&str; 7] = ["continuedFrom", "agents", "agentConfigId", "agentId", "startedBy", "title", "projectId"];

/// The projects store the rail last saw, with a revision that moves when it changes.
#[derive(Default)]
pub struct Stamps {
    projects: RefCell<(model::projects::State, u64)>,
}

/// Revisions are unique across `Stamps`, so a reset rail never reuses one for other data.
fn next_rev() -> u64 {
    static REV: AtomicU64 = AtomicU64::new(1);
    REV.fetch_add(1, Ordering::Relaxed)
}

impl Stamps {
    fn projects(&self, store: &model::projects::State) -> u64 {
        let mut seen = self.projects.borrow_mut();
        if seen.1 == 0 || seen.0 != *store {
            *seen = (store.clone(), next_rev());
        }
        seen.1
    }
}

/// The lists' inputs: the window and theme they draw in, the rail's own state, and every
/// model value a project row, chat row or status mark reads.
pub(crate) fn inputs(s: &State, t: &'static Tokens, collapsed: bool, still: bool) -> u64 {
    inputs_at(s, t, collapsed, still, crate::ids::now_ms())
}

/// [`inputs`] with the age labels read at `now` (epoch milliseconds).
pub(crate) fn inputs_at(s: &State, t: &'static Tokens, collapsed: bool, still: bool, now: f64) -> u64 {
    let mut h = DefaultHasher::new();
    (std::ptr::from_ref(t) as usize, collapsed, still, crate::thread_window::supported()).hash(&mut h);
    rail(s, &mut h);
    s.rail.stamps.projects(&s.session.projects.store).hash(&mut h);
    (&s.layout.record.chats_hidden_by_project, &s.layout.record.worktree_pick_by_project, s.session.status == Status::Live).hash(&mut h);
    chats(s, now, &mut h);
    live(s, &mut h);
    agents(s, &mut h);
    project_icons(s, collapsed, &mut h);
    h.finish()
}

/// The rail's own state: open menus, rename, focus and hover, expanded lists and drags.
fn rail(s: &State, h: &mut DefaultHasher) {
    let r = &s.rail;
    s.overlays.keys().hash(h);
    r.rename.as_ref().map(|r| (&r.target, &r.edit)).hash(h);
    (&r.project, &r.chat, r.at.is_none(), &r.hovered_chat, &r.focused_chat, &r.focused_project, &r.shown_all, r.show_archived).hash(h);
    (r.drag.desktop.get(), r.drag.still.get(), s.session.workspace.dragged_chat()).hash(h);
    // A project drag moves rows every pointer move; it is rare, so it is hashed whole.
    if let Some(drag) = &r.project_drag {
        format!("{drag:?}{:?}", r.project_drag_geometry).hash(h);
    }
}

/// The chat list, its index rows, and each row's age label.
fn chats(s: &State, now: f64, h: &mut DefaultHasher) {
    s.session.chats.rev().hash(h);
    for chat in s.session.chats.list() {
        crate::ids::age_parts(now, chat.last_activity_at).hash(h);
    }
    for entry in s.session.chat.acp.session_index.iter().chain(&s.rail.listed) {
        entry.get("id").and_then(Value::as_str).hash(h);
        for field in INDEX_FIELDS {
            match entry.get(field) {
                Some(Value::Array(items)) => {
                    items.len().hash(h);
                    for item in items {
                        item.as_str().hash(h);
                    }
                }
                other => {
                    usize::MAX.hash(h);
                    other.and_then(Value::as_str).hash(h);
                }
            }
        }
    }
}

/// Live work: the host's chat records, this client's sessions and agents, the chats on screen
/// and open in tabs, and the terminals.
fn live(s: &State, h: &mut DefaultHasher) {
    let acp = &s.session.chat.acp;
    for (id, record) in &s.rail.live.activity.sessions {
        (id, record.busy, record.needs_you, record.unread, &record.project_id, acp.is_ephemeral_session(id)).hash(h);
    }
    for (id, session) in &acp.sessions {
        let project = session.rest.get("projectId").and_then(Value::as_str);
        (id, std::mem::discriminant(&session.status), session.turn_busy(), &session.agent_id, project, &session.last_error).hash(h);
        acp.is_ephemeral_session(id).hash(h);
    }
    for (agent, status) in &acp.agent_status {
        (agent, status.as_str()).hash(h);
    }
    s.needs_you_chats().hash(h);
    s.viewing().hash(h);
    crate::view::active_chat_session(s).hash(h);
    for terminal in s.session.terms.sessions.sessions.values() {
        let live = terminal.status == model::terminal::Status::Live;
        (&terminal.id, &terminal.project_id, live, s.rail.live.output_at.contains_key(&terminal.id)).hash(h);
    }
}

/// What a chat's agent icon resolves through: the agent configs, the chats' config
/// namespaces, the live agents' configs, and the icons' own overlay and decodes.
fn agents(s: &State, h: &mut DefaultHasher) {
    for config in &s.session.composer.agents {
        let text = |key: &str| config.raw.get(key).and_then(Value::as_str);
        (&config.id, &config.name, text("templateId"), text("icon")).hash(h);
    }
    s.session.composer.namespaces.hash(h);
    for (key, live) in &s.session.chat.acp.config_to_live_agent {
        (key, live.as_str()).hash(h);
    }
    s.agent_icons.revision().hash(h);
}

/// Whether each drawn project's logo has decoded. Asking keeps the pictures the rail shows in
/// use, as drawing them did.
fn project_icons(s: &State, collapsed: bool, h: &mut DefaultHasher) {
    let Some(images) = s.session.chat.images.as_ref() else { return };
    for project in crate::rail_view::drawn_projects(s, collapsed) {
        let ready = crate::project_icons::data_uri(project)
            .and_then(|src| images.get(src))
            .map(|image| image.is_ready() && image.error().is_none());
        (&project.id, ready).hash(h);
    }
}

#[cfg(test)]
#[path = "rail_stamp_tests.rs"]
mod tests;
