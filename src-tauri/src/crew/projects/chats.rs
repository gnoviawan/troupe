//! The chats that go on in the projects: those that work, those that wait for
//! the user and those that ended lately. A chat of the crew, one the user
//! archived and one Troupe opened for itself are none of them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde_json::Value;

use super::Sources;
use crate::acp::host_mcp::chat_reader::agent_name;
use crate::acp::session_persistence::{SessionIndexEntry, SessionKind};
use crate::crew::store::CrewStore;

/// For how long an ended chat is told of.
const ENDED_LATELY_MS: u64 = 48 * 60 * 60 * 1000;
/// Where the sidebar keeps what the user archived.
const LAYOUT: &str = "shared/cas/sidebar/layout";
/// The layout this host reads. Another one may say it otherwise.
const LAYOUT_VERSION: u64 = 1;
/// A chat that changed its AI goes on in another one; so many in a row count.
const MAX_LINKS: usize = 20;

/// What a chat does, the one to tell first first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Doing {
    /// For the user.
    Waits,
    Works,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chat {
    pub id: String,
    pub title: Option<String>,
    /// The agent, and its model when that is known.
    pub ai: Option<String>,
    pub doing: Doing,
    /// Epoch ms.
    pub last_at: u64,
}

/// The chats of each project by its id, in the order to tell them. `None` when
/// the host cannot say which of them the user archived.
#[derive(Debug, Default)]
pub(super) struct Chats(Option<BTreeMap<String, Vec<Chat>>>);

impl Chats {
    pub(super) fn of(&self, project: &str) -> Option<Vec<Chat>> {
        let all = self.0.as_ref()?;
        Some(all.get(project).cloned().unwrap_or_default())
    }
}

/// The chats that the user archived. `None` when nobody can say.
fn archived(sources: &Sources) -> Option<BTreeSet<String>> {
    let layout = match sources.layout.peek(LAYOUT) {
        Ok(Some(stored)) => stored,
        Ok(None) => return Some(BTreeSet::new()),
        Err(_) => {
            log::warn!("[crew] the archived chats could not be read, so no chat is told of");
            return None;
        }
    };
    let layout = layout.get("data").unwrap_or(&layout);
    if layout.get("version").and_then(Value::as_u64) != Some(LAYOUT_VERSION) {
        return None;
    }
    let chats = layout.get("chats").and_then(Value::as_object);
    let is_archived = |chat: &Value| chat.get("archivedAt").is_some_and(Value::is_number);
    let archived = chats.into_iter().flatten();
    let archived = archived.filter(|(_, chat)| is_archived(chat));
    Some(archived.map(|(id, _)| id.clone()).collect())
}

fn has_messages(entry: &SessionIndexEntry) -> bool {
    entry.message_count > 0 || entry.last_seq > 0
}

impl CrewStore {
    /// The chats of the projects `ids` at `now` (epoch ms). Blocking.
    pub(super) fn chats_of_projects(&self, ids: &[String], now: u64) -> Chats {
        let Some(sources) = self.projects.sources.get() else {
            return Chats::default();
        };
        let (Some(saved), Some(archived)) = (sources.relay.persistence(), archived(sources)) else {
            return Chats::default();
        };
        let entries = saved.list_sessions();
        let by_id: HashMap<&str, &SessionIndexEntry> = entries
            .iter()
            .map(|entry| (entry.session_id.as_str(), entry))
            .collect();
        let goes_on: BTreeSet<&str> = entries
            .iter()
            .filter(|entry| has_messages(entry))
            .filter_map(|entry| entry.continued_from.as_deref())
            .collect();
        let mut all: BTreeMap<String, Vec<Chat>> = BTreeMap::new();
        for entry in &entries {
            let id = entry.session_id.as_str();
            let project = entry.project_id.as_ref().filter(|id| ids.contains(id));
            let Some(project) = project else {
                continue;
            };
            let before = |entry: &&SessionIndexEntry| {
                let before = entry.continued_from.as_deref()?;
                by_id.get(before).copied()
            };
            let whole = || std::iter::successors(Some(entry), before).take(MAX_LINKS);
            let is_the_users = entry.kind == SessionKind::Project
                && self.chat_index().seat(id).is_none()
                && !self.homes.holds_path(Path::new(&entry.cwd))
                && !saved.is_temporary_session(id);
            if !is_the_users
                || !has_messages(entry)
                || goes_on.contains(id)
                || whole().any(|part| archived.contains(&part.session_id))
            {
                continue;
            }
            let activity = sources.relay.chat_activity().get(id);
            let doing = if activity.needs_you {
                Doing::Waits
            } else if activity.busy {
                Doing::Works
            } else if now.saturating_sub(entry.last_activity_at) <= ENDED_LATELY_MS {
                Doing::Ended
            } else {
                continue;
            };
            let chat = Chat {
                id: id.to_string(),
                title: whole().find_map(|part| part.title.clone()),
                ai: ai_of(entry),
                doing,
                last_at: entry.last_activity_at,
            };
            all.entry(project.clone()).or_default().push(chat);
        }
        for chats in all.values_mut() {
            chats.sort_by_key(|chat| (chat.doing, std::cmp::Reverse(chat.last_at)));
        }
        Chats(Some(all))
    }
}

fn ai_of(entry: &SessionIndexEntry) -> Option<String> {
    let namespace = entry.stable_agent_namespace.as_deref();
    let id = namespace.and_then(|namespace| namespace.strip_prefix("config:"));
    let agent = agent_name(namespace).or_else(|| id.map(str::to_string));
    match (agent, &entry.model_name) {
        (Some(agent), Some(model)) => Some(format!("{agent}, {model}")),
        (agent, model) => agent.or_else(|| model.clone()),
    }
}
