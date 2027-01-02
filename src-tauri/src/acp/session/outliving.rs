//! Requests that outlive the prompt turn they were raised in.
//!
//! - An async question (Codex `request_user_input_async`): the agent goes on
//!   without the answer, so the end of a turn, also a cancelled one, leaves it
//!   open. It ends with its answer or its session.
//! - A permission request of a native subagent: the child works on after the
//!   chat's turn. A normal turn end keeps it while the child works. It ends
//!   when the child stops working, the user cancels, or the session closes.

use std::collections::{HashMap, HashSet};

use super::{DrainedPermissions, DriverState, PendingElicitation, PendingPermission, TurnEnd};

#[derive(Default)]
pub(super) struct Outliving {
    /// Ids of the pending elicitations that are async questions.
    questions: HashSet<String>,
    /// The native child session behind each pending permission it raised.
    children: HashMap<String, String>,
}

impl DriverState {
    fn prune_outliving(&mut self) {
        let (questions, permissions) = (&self.pending_elicitations, &self.pending_permissions);
        self.outliving
            .questions
            .retain(|id| questions.contains_key(id));
        self.outliving
            .children
            .retain(|id, _| permissions.contains_key(id));
    }

    /// Mark the pending elicitation `request_id` as an async question. Only a
    /// chat the driver holds keeps one: an orchestrated child's requests end
    /// with its run. Returns whether it was marked.
    pub(crate) fn keep_question_open(&mut self, request_id: &str) -> bool {
        self.prune_outliving();
        let held = self
            .pending_elicitations
            .get(request_id)
            .is_some_and(|item| self.session_roots.contains_key(&item.session_id));
        if held {
            self.outliving.questions.insert(request_id.to_string());
        }
        held
    }

    pub(crate) fn is_open_question(&self, request_id: &str) -> bool {
        self.outliving.questions.contains(request_id)
            && self.pending_elicitations.contains_key(request_id)
    }

    /// Pending elicitations an agent waits for. An async question holds
    /// nothing up, so it does not keep an idle agent alive.
    pub(super) fn blocking_elicitations(&self) -> usize {
        let open = self
            .outliving
            .questions
            .iter()
            .filter(|id| self.pending_elicitations.contains_key(*id))
            .count();
        self.pending_elicitations.len() - open
    }

    /// The elicitations that end with a turn of `session_id`, or with a stop
    /// of it: all but its async questions.
    pub(crate) fn end_turn_elicitations(&mut self, session_id: &str) -> Vec<PendingElicitation> {
        let ids: Vec<String> = self
            .pending_elicitations
            .iter()
            .filter(|(id, item)| {
                self.parked_for(session_id, &item.session_id)
                    && !self.outliving.questions.contains(*id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        ids.into_iter()
            .filter_map(|id| self.pending_elicitations.remove(&id))
            .collect()
    }

    /// Remember that `from` raised the pending permission `request_id`.
    /// Returns the child's id when `from` is a native subagent of a chat this
    /// driver holds.
    pub(crate) fn note_child_permission(&mut self, request_id: &str, from: &str) -> Option<String> {
        let route = self.subagents.route(from)?;
        if !route.in_chat || !self.session_roots.contains_key(&route.root_session_id) {
            return None;
        }
        self.prune_outliving();
        self.outliving
            .children
            .insert(request_id.to_string(), from.to_string());
        Some(from.to_string())
    }

    /// Whether the turn `number` of `session_id` ended in a way that leaves
    /// its children's requests open: the agent ended it, nobody stopped it,
    /// and the session stays.
    pub(crate) fn turn_leaves_children(&self, session_id: &str, number: u64, end: TurnEnd) -> bool {
        matches!(end, TurnEnd::Stopped)
            && self.is_turn_steerable(session_id)
            && !self.is_turn_replaced(session_id, number)
            && !self.closing.contains_key(session_id)
    }

    fn outlives_turn(&self, request_id: &str) -> bool {
        self.outliving
            .children
            .get(request_id)
            .and_then(|child| self.subagents.route(child))
            .is_some_and(|route| !route.ended)
    }

    fn drain_permissions_where(
        &mut self,
        ends: impl Fn(&Self, &str, &PendingPermission) -> bool,
    ) -> DrainedPermissions {
        let ids: Vec<String> = self
            .pending_permissions
            .iter()
            .filter(|(id, permission)| ends(self, id, permission))
            .map(|(id, _)| id.clone())
            .collect();
        let drained: Vec<(String, PendingPermission)> = ids
            .into_iter()
            .filter_map(|id| self.pending_permissions.remove_entry(&id))
            .collect();
        for (_, permission) in &drained {
            self.background_commands
                .permission_cancelled(&permission.session_id, &permission.tool_call_id);
        }
        self.prune_outliving();
        DrainedPermissions::new(drained)
    }

    /// [`Self::drain_session`] at the end of a turn. With `keep_children` the
    /// requests of working native children stay.
    pub(crate) fn drain_turn(
        &mut self,
        session_id: &str,
        keep_children: bool,
    ) -> DrainedPermissions {
        self.drain_permissions_where(|state, id, permission| {
            state.parked_for(session_id, &permission.session_id)
                && !(keep_children && state.outlives_turn(id))
        })
    }

    /// [`Self::finish_own_turn`], and with `keep_children` the ids of the
    /// requests that stay open.
    pub(crate) fn end_own_turn(
        &mut self,
        session_id: &str,
        number: u64,
        keep_children: bool,
    ) -> Option<(DrainedPermissions, Vec<String>)> {
        if !keep_children {
            let drained = self.finish_own_turn(session_id, number)?;
            return Some((drained, Vec::new()));
        }
        if self.is_turn_replaced(session_id, number) {
            return None;
        }
        self.clear_turn(session_id);
        let drained = self.drain_turn(session_id, true);
        let mut kept: Vec<String> = self
            .pending_permissions
            .iter()
            .filter(|(_, permission)| permission.session_id == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        kept.sort();
        Some((drained, kept))
    }

    /// The requests of native children that no longer work, with the chat
    /// each was parked under.
    pub(crate) fn drain_ended_children(
        &mut self,
    ) -> Option<(Vec<(String, String)>, DrainedPermissions)> {
        if self.outliving.children.is_empty() {
            return None;
        }
        let ended: Vec<(String, String)> = self
            .outliving
            .children
            .keys()
            .filter(|id| !self.outlives_turn(id))
            .filter_map(|id| {
                let permission = self.pending_permissions.get(id)?;
                Some((id.clone(), permission.session_id.clone()))
            })
            .collect();
        if ended.is_empty() {
            return None;
        }
        let drained = self.drain_permissions_where(|state, id, _| {
            state.outliving.children.contains_key(id) && !state.outlives_turn(id)
        });
        Some((ended, drained))
    }
}
