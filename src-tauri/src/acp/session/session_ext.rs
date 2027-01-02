//! What a driver keeps for the session extensions of its agent
//! (`manager::session_ext`): the negotiated capabilities and the history a
//! read collects.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::DriverState;

/// The session extensions one agent negotiated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SessionExtCaps {
    /// The agent is Codex.
    pub codex: bool,
    /// The host's Pi adapter serves these.
    pub pi: bool,
    /// `_session/read` replays a history without opening the session.
    pub read: bool,
    /// `session/options` previews the controls of a stored session.
    pub options: bool,
    /// A new session can stay out of the agent's history.
    pub ephemeral: bool,
    pub close: bool,
    pub delete: bool,
    /// `session/fork`.
    pub fork: bool,
    /// The host asked for cursors and the agent announces them.
    pub cursors: bool,
}

/// The updates one read collected, in the order they came.
#[derive(Debug, Default)]
pub(crate) struct Collected {
    pub updates: Vec<Value>,
    pub last: Option<tokio::time::Instant>,
}

#[derive(Debug, Default)]
pub(crate) struct SessionExtState {
    /// The launch config names Codex, so `initialize` asks for cursors.
    pub asks_cursors: bool,
    pub caps: SessionExtCaps,
    /// Reads that keep the raw updates of a session.
    pub collecting: HashMap<String, Collected>,
    /// Sessions the agent keeps out of its history.
    pub throwaway: HashSet<String>,
}

impl SessionExtState {
    pub(super) fn forget(&mut self, session_id: &str) {
        self.throwaway.remove(session_id);
    }
}

impl DriverState {
    pub(crate) fn session_ext(&mut self) -> &mut SessionExtState {
        &mut self.session_ext
    }

    pub(crate) fn session_ext_caps(&self) -> SessionExtCaps {
        self.session_ext.caps
    }

    /// What the agent of `session_id` knows of the contract.
    pub(crate) fn told_of(&self, session_id: &str) -> Option<crate::acp::host_mcp::contract::Told> {
        self.told.get(session_id).copied()
    }
}
