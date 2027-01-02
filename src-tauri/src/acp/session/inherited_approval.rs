//! The auto-approval policy a native subagent inherits.
//!
//! A native subagent runs inside the agent of the session that spawned it, so
//! it takes the policy of the nearest ancestor that has one. The walk stops at
//! the session that agent opened: a chat, or an orchestrated run. A run without
//! a policy asks the user, and never takes the policy of the run or chat that
//! started it.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::{
    PermissionOption, RequestPermissionOutcome, ToolCallUpdate, ToolKind,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::DriverState;

/// Tool calls whose kind is kept per inheriting session.
const MAX_CALLS: usize = 4096;
/// Ancestors walked at most.
const MAX_DEPTH: usize = 64;

/// The kinds of the tool calls of sessions that inherit a policy. Tool call
/// ids are scoped to their session.
#[derive(Default)]
pub(super) struct InheritedCalls(HashMap<String, HashMap<String, ToolKind>>);

impl InheritedCalls {
    pub(super) fn forget(&mut self, session: &str) {
        self.0.remove(session);
    }
}

impl DriverState {
    /// The session whose auto-approval policy `session` follows.
    pub(crate) fn approval_owner<'a>(&'a self, session: &'a str) -> Option<&'a str> {
        let mut at = session;
        for _ in 0..MAX_DEPTH {
            if self.tool_policies.is_auto_approved(at) {
                return Some(at);
            }
            if self.tool_policies.has_allowlist(at) {
                return None;
            }
            let route = self.subagents.route(at)?;
            // A run's own route names a parent outside this agent.
            if route.seeded {
                return None;
            }
            let parent = route.parent_session_id.as_str();
            match self.subagents.route(parent) {
                Some(above) if above.root_session_id != route.root_session_id => return None,
                // The parent is gone: nothing says whose policy held.
                None if route.parent_dispatch_id.is_some() => return None,
                _ => at = parent,
            }
        }
        None
    }

    /// Remember the kind of a tool call before its update is re-addressed to
    /// the chat, for a later permission request that leaves the kind out.
    pub(crate) fn note_child_call_kind(&mut self, session: &str, update: &Map<String, Value>) {
        if !self.tool_policies.any_auto_approved() {
            return;
        }
        let Some(call) = update.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let kind = match update.get("kind") {
            Some(kind) => ToolKind::deserialize(kind).ok(),
            None if update.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call") => {
                Some(ToolKind::default())
            }
            None => None,
        };
        let Some(kind) = kind else { return };
        let Some(owner) = self.approval_owner(session) else {
            return;
        };
        if owner == session {
            self.tool_policies.note_auto_call(session, call, Some(kind));
            return;
        }
        let calls = self
            .inherited_calls
            .0
            .entry(session.to_string())
            .or_default();
        if calls.len() >= MAX_CALLS && !calls.contains_key(call) {
            calls.clear();
        }
        calls.insert(call.to_string(), kind);
    }

    /// The host's allow-once answer under the policy `session` has or
    /// inherits, or `None` when the request goes to the user.
    pub(crate) fn inherited_approval(
        &self,
        session: &str,
        tool_call: &ToolCallUpdate,
        options: &[PermissionOption],
    ) -> Option<RequestPermissionOutcome> {
        let owner = self.approval_owner(session)?;
        if owner == session {
            return self
                .tool_policies
                .auto_approval(session, tool_call, options);
        }
        let kind = tool_call.fields.kind.or_else(|| {
            let calls = self.inherited_calls.0.get(session)?;
            calls.get(tool_call.tool_call_id.0.as_ref()).copied()
        })?;
        let mut known = tool_call.clone();
        known.fields.kind = Some(kind);
        let outcome = self.tool_policies.auto_approval(owner, &known, options)?;
        log::debug!(
            "[acp] subagent {} follows the approval policy of {}",
            crate::logging::redact_session_id(session),
            crate::logging::redact_session_id(owner)
        );
        Some(outcome)
    }
}

#[cfg(test)]
#[path = "inherited_approval_tests.rs"]
mod tests;
