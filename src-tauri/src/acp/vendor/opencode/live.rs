//! What the rest of the host may read of a running OpenCode adapter.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;

use super::{Launch, Role};

static AGENTS: LazyLock<Mutex<HashMap<String, Arc<Live>>>> = LazyLock::new(Mutex::default);

/// One running adapter.
pub(crate) struct Live {
    pub role: Role,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    version: String,
    sessions: HashSet<String>,
    /// Child session to its chat.
    roots: HashMap<String, String>,
}

/// The adapter of agent `agent_id`, once it runs for an OpenCode 2.
pub(crate) fn live(agent_id: &str) -> Option<Arc<Live>> {
    let live = AGENTS.lock().get(agent_id).cloned()?;
    let on = !live.state.lock().version.is_empty();
    on.then_some(live)
}

pub(super) fn register(launch: &Launch) -> Arc<Live> {
    let live = Arc::new(Live {
        role: launch.role,
        state: Mutex::default(),
    });
    if !launch.agent_id.is_empty() {
        AGENTS.lock().insert(launch.agent_id.clone(), live.clone());
    }
    live
}

pub(super) fn forget(agent_id: &str) {
    AGENTS.lock().remove(agent_id);
}

impl Live {
    pub(super) fn set_version(&self, version: &str) {
        self.state.lock().version = version.to_string();
    }

    pub(crate) fn version(&self) -> String {
        self.state.lock().version.clone()
    }

    pub(super) fn opened(&self, session: &str) {
        self.state.lock().sessions.insert(session.to_string());
    }

    pub(super) fn closed(&self, session: &str) {
        let mut state = self.state.lock();
        state.sessions.remove(session);
        state.roots.retain(|_, root| root != session);
    }

    pub(super) fn child(&self, child: &str, root: &str) {
        self.state
            .lock()
            .roots
            .insert(child.to_string(), root.to_string());
    }

    /// The open chat that `session`, a chat or a child of one, belongs to.
    pub(crate) fn root(&self, session: &str) -> Option<String> {
        let chat = super::relink::chat_of(self, session);
        let state = self.state.lock();
        let session = chat.as_deref().unwrap_or(session);
        if state.sessions.contains(session) {
            return Some(session.to_string());
        }
        state.roots.get(session).cloned()
    }
}

/// A running adapter of `agent_id` for tests outside the adapter.
#[cfg(test)]
pub(crate) fn live_for_test(agent_id: &str, sessions: &[&str]) -> Arc<Live> {
    let live = register(&Launch { agent_id: agent_id.to_string(), ..Launch::default() });
    live.set_version("2.7.0");
    sessions.iter().for_each(|session| live.opened(session));
    live
}

#[cfg(test)]
impl Live {
    pub(crate) fn adopt_for_test(&self, child: &str, root: &str) {
        self.child(child, root);
    }
}
