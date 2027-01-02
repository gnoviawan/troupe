#![allow(dead_code)] // SKELETON
//! What the driver keeps for an agent behind the OpenCode adapter.

use std::sync::Arc;

use super::DriverState;
use crate::acp::vendor::opencode::Live;

#[derive(Default)]
pub(crate) struct OpenCodeState {
    live: Option<Arc<Live>>,
    pub(crate) safety: Safety,
    pub(crate) sessions: Sessions,
    pub(crate) prompt: Prompt,
    pub(crate) turns: Turns,
    pub(crate) status: Status,
    pub(crate) errors: Errors,
}

#[derive(Default)]
pub(crate) struct Safety {
    /// The launch config, until the agent answered `initialize`.
    pub(crate) config: Option<crate::acp::config::AgentConfig>,
}

#[derive(Default)]
pub(crate) struct Sessions {}

pub(crate) use super::opencode_prompt::Prompt;

#[path = "opencode_turns.rs"]
mod turns;
pub(crate) use turns::Turns;

#[derive(Default)]
pub(crate) struct Status {
    /// Chats whose goal this process reported or checked.
    pub(crate) goals_seen: std::collections::HashSet<String>,
}

#[derive(Default)]
pub(crate) struct Errors {}

#[allow(dead_code)] // SKELETON
impl OpenCodeState {
    pub(crate) fn set(&mut self, live: Option<Arc<Live>>) {
        self.live = live;
    }

    /// The adapter runs for this agent.
    pub(crate) fn on(&self) -> bool {
        self.live.is_some()
    }

    #[allow(dead_code)] // SKELETON
    pub(crate) fn live(&self) -> Option<&Arc<Live>> {
        self.live.as_ref()
    }
}

impl DriverState {
    pub(crate) fn opencode(&self) -> &OpenCodeState {
        &self.opencode
    }

    pub(crate) fn opencode_mut(&mut self) -> &mut OpenCodeState {
        &mut self.opencode
    }
}
