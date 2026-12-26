//! The rail lists' cache stamp: everything the cached project and chat lists
//! (`rail_view::lists`) read, folded into the `u64` their region is keyed by. Large
//! collections come in as revisions or as fingerprints of only the fields the rail reads;
//! small values are hashed whole. An input missing here is a stale rail, so every read the
//! lists make must have a line below.

use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use client::link::Status;
use serde_json::Value;
use theme::Tokens;

use crate::State;

/// The index row fields the rail reads: the fold's edge, a row's agents, the parent and its
/// title, the agent config an icon resolves through, and a needs-you chat's project.
const INDEX_FIELDS: [&str; 7] = ["continuedFrom", "agents", "agentConfigId", "agentId", "startedBy", "title", "projectId"];

/// What the stamp keeps between commits: the projects store it last saw with a revision that
/// moves when it changes, and the index fingerprint with the revisions it was taken at.
#[derive(Default)]
pub struct Stamps {
    projects: RefCell<(model::projects::State, u64)>,
    index: Cell<(u64, u64, u64)>,
    /// The parts the last commit's stamp had, to name the ones that moved.
    last: Cell<Option<[u64; PARTS]>>,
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

    /// The index rows' fingerprint, walked again only when either list's revision moved.
    fn index(&self, s: &State) -> u64 {
        let revs = (s.session.chat.acp.session_index.rev(), s.rail.listed.rev());
        let (index, listed, print) = self.index.get();
        if (index, listed) == revs {
            return print;
        }
        let print = part(|h| {
            for rows in [&*s.session.chat.acp.session_index, &*s.rail.listed] {
                rows.len().hash(h);
                for entry in rows {
                    index_row(entry, h);
                }
            }
        });
        self.index.set((revs.0, revs.1, print));
        print
    }
}

fn part(f: impl FnOnce(&mut DefaultHasher)) -> u64 {
    let mut h = DefaultHasher::new();
    f(&mut h);
    h.finish()
}

/// How many named parts the stamp has.
const PARTS: usize = 20;

/// The lists' inputs: the window and theme they draw in, the rail's own state, and every
/// model value a project row, chat row or status mark reads.
pub(crate) fn inputs(s: &State, t: &'static Tokens, collapsed: bool, still: bool) -> u64 {
    let parts = parts(s, t, collapsed, still, crate::ids::now_ms());
    let values = parts.map(|(_, value)| value);
    if let Some(last) = s.rail.stamps.last.replace(Some(values))
        && last != values
    {
        let moved: Vec<&str> = parts.iter().zip(last).filter(|((_, now), was)| now != was).map(|((name, _), _)| *name).collect();
        log::debug!("[rail] lists stamp moved: {}", moved.join(", "));
    }
    fold(&parts)
}

fn fold(parts: &[(&'static str, u64); PARTS]) -> u64 {
    part(|h| parts.iter().for_each(|(_, value)| value.hash(h)))
}

#[cfg(test)]
/// [`inputs`] with the age labels read at `now` (epoch milliseconds).
pub(crate) fn inputs_at(s: &State, t: &'static Tokens, collapsed: bool, still: bool, now: f64) -> u64 {
    fold(&parts(s, t, collapsed, still, now))
}

/// The stamp by part, named so a test can say which one moved between two commits.
pub(crate) fn parts(s: &State, t: &'static Tokens, collapsed: bool, still: bool, now: f64) -> [(&'static str, u64); PARTS] {
    let r = &s.rail;
    let acp = &s.session.chat.acp;
    [
        ("window", part(|h| (std::ptr::from_ref(t) as usize, collapsed, still, crate::thread_window::supported()).hash(h))),
        ("overlays", part(|h| s.overlays.keys().hash(h))),
        ("rename", part(|h| r.rename.as_ref().map(|r| (&r.target, &r.edit)).hash(h))),
        (
            "rail",
            part(|h| (&r.project, &r.chat, &r.folder, r.filter.as_ref().map(|f| (f.text.as_str(), f.focused)), r.at.is_none(), &r.hovered_chat, &r.focused_chat, &r.focused_project, &r.shown_all, &r.folded_sections, r.show_archived).hash(h)),
        ),
        (
            "drag",
            part(|h| {
                (r.drag.desktop.get(), r.drag.still.get(), s.session.workspace.dragged_chat(), &r.drag.drop).hash(h);
                // A project drag moves rows every pointer move; it is rare, so it is hashed whole.
                if let Some(drag) = &r.project_drag {
                    format!("{drag:?}{:?}", r.project_drag_geometry).hash(h);
                }
            }),
        ),
        ("projects", r.stamps.projects(&s.session.projects.store)),
        (
            "layout",
            part(|h| (&s.layout.record.chats_hidden_by_project, &s.layout.record.worktree_pick_by_project, s.session.status == Status::Live, s.session.sidebar.generation).hash(h)),
        ),
        ("chats", s.session.chats.rev()),
        ("ages", part(|h| s.session.chats.list().iter().for_each(|chat| crate::ids::age_parts(now, chat.last_activity_at).hash(h)))),
        ("index", r.stamps.index(s)),
        (
            "activity",
            part(|h| {
                for (id, record) in &r.live.activity.sessions {
                    (id, record.busy, record.needs_you, record.unread, &record.project_id, acp.is_ephemeral_session(id)).hash(h);
                }
            }),
        ),
        (
            "sessions",
            part(|h| {
                for (id, session) in &acp.sessions {
                    let project = session.rest.get("projectId").and_then(Value::as_str);
                    (id, std::mem::discriminant(&session.status), session.turn_busy(), &session.agent_id, project, &session.last_error).hash(h);
                    acp.is_ephemeral_session(id).hash(h);
                }
                for (agent, status) in &acp.agent_status {
                    (agent, status.as_str()).hash(h);
                }
            }),
        ),
        ("needs_you", part(|h| s.needs_you_chats().hash(h))),
        ("viewing", part(|h| (s.viewing(), crate::view::active_chat_session(s)).hash(h))),
        (
            "terminals",
            part(|h| {
                for terminal in s.session.terms.sessions.sessions.values() {
                    let live = terminal.status == model::terminal::Status::Live;
                    (&terminal.id, &terminal.project_id, live, r.live.output_at.contains_key(&terminal.id)).hash(h);
                }
            }),
        ),
        (
            "agents",
            part(|h| {
                for config in &s.session.composer.agents {
                    let text = |key: &str| config.raw.get(key).and_then(Value::as_str);
                    (&config.id, &config.name, text("templateId"), text("icon")).hash(h);
                }
                s.session.composer.namespaces.hash(h);
                for (key, live) in &acp.config_to_live_agent {
                    (key, live.as_str()).hash(h);
                }
            }),
        ),
        ("agent_icons", s.agent_icons.revision()),
        ("project_icons", part(|h| project_icons(s, collapsed, h))),
        ("computers", part(|h| computers(s, h))),
        // The order hold (`rail_view_options`): its end re-sorts what activity moved, and a
        // refused drag's hint shows on its row. Entering the rail changes neither.
        ("hold", part(|h| (r.hold.releases, r.hold.hint.as_ref().map(|(id, _)| id)).hash(h))),
    ]
}

/// One index row: its id and the fields the rail reads, as the code reads them (strings, and
/// `agents` as a list of strings).
fn index_row(entry: &serde_json::Map<String, Value>, h: &mut DefaultHasher) {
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

/// The Projects list's computer sections (`rail_hosts_view::sections`): which computer is
/// shown, each parked computer's name, status, fold and projects, and its icons' readiness.
fn computers(s: &State, h: &mut DefaultHasher) {
    if s.fleet.parked.is_empty() {
        return;
    }
    (&s.host_switcher.active_host_id, &s.fleet.folded).hash(h);
    crate::rail_hosts_view::computer_label(s, &s.host_switcher.active_host_id).hash(h);
    crate::rail_hosts_view::status_words(&s.session.status).hash(h);
    for (id, parked) in &s.fleet.parked {
        (id, crate::rail_hosts_view::computer_label(s, id)).hash(h);
        crate::rail_hosts_view::status_words(&parked.session.status).hash(h);
        // An offline computer folds unless opened, and lists its saved chats.
        let offline = crate::fleet::parked_offline(parked);
        (offline, s.computer_folded(id)).hash(h);
        if offline {
            for chat in s.offline_chats.host_chats(id) {
                (&chat.chat_id, &chat.title).hash(h);
            }
            continue;
        }
        let store = &parked.session.projects.store;
        parked.rail.stamps.projects(store).hash(h);
        let images = parked.session.chat.images.as_ref();
        for project in store.projects.iter().filter(|p| p.is_archived != Some(true)) {
            let ready = crate::project_icons::data_uri(project)
                .and_then(|src| images?.get(src))
                .map(|image| image.is_ready() && image.error().is_none());
            (&project.id, ready).hash(h);
        }
    }
}
