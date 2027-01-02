//! Requests of native subagents that outlive their chat's turn.
//!
//! Claude Agent ACP ends a prompt turn while background subagents still run,
//! and those keep asking. A request of a working native child in the chat's
//! own agent belongs to that child: a normal turn end leaves it open, and it
//! ends when the child stops working, the user cancels, or the chat closes.
//! Its end is announced, so the relay and the clients drop it.
//!
//! It holds on connections that advertised native subagents. Requests of an
//! orchestrated run, and of the native children inside it, end
//! with the run's turn as before.

use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol::v1::schema::{CreateElicitationResponse, ElicitationAction};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::Notify;

use super::{DrainedPermissions, DriverState, PendingElicitation, PendingQuestion, TurnEnd};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::events;
use crate::web::EventSink;

/// The field on a request event that names the native child it belongs to.
pub(crate) const CHILD_REQUEST_KEY: &str = "subagentId";

/// Payload of [`events::EVENT_ELICITATION_CANCELLED`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ElicitationCancelledEvent {
    pub agent_id: AgentId,
    pub session_id: SessionId,
    pub request_id: String,
}

/// Whether a request event belongs to a native child and outlives its turn.
pub(crate) fn outlives_turn(payload: &Value) -> bool {
    payload
        .get(CHILD_REQUEST_KEY)
        .and_then(Value::as_str)
        .is_some_and(|child| !child.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChildRequestKind {
    Permission,
    Question,
    Elicitation,
}

struct Owner {
    child: String,
    root: String,
    kind: ChildRequestKind,
    /// The request event went out, so its end has to go out too.
    announced: bool,
}

struct Announcer {
    sinks: Vec<Arc<dyn EventSink>>,
    agent_id: AgentId,
}

impl Announcer {
    fn announce(&self, id: String, owner: Owner) {
        let agent_id = self.agent_id.clone();
        let session_id = SessionId::new(owner.root.clone());
        let sid = Some(owner.root.as_str());
        match owner.kind {
            ChildRequestKind::Permission => events::fan_out(
                &self.sinks,
                sid,
                events::EVENT_PERMISSION_RESOLVED,
                &events::PermissionResolvedEvent {
                    agent_id,
                    session_id,
                    request_id: id,
                    answered_by: None,
                    refused_tool: None,
                },
            ),
            ChildRequestKind::Question => events::fan_out(
                &self.sinks,
                sid,
                events::EVENT_QUESTION_CANCELLED,
                &events::QuestionCancelledEvent {
                    agent_id,
                    session_id,
                    question_id: id,
                },
            ),
            ChildRequestKind::Elicitation => events::fan_out(
                &self.sinks,
                sid,
                events::EVENT_ELICITATION_CANCELLED,
                &ElicitationCancelledEvent {
                    agent_id,
                    session_id,
                    request_id: id,
                },
            ),
        }
    }
}

/// The ends of child requests that wait to be announced outside the state
/// lock. Lock order: `order`, then the driver state.
#[derive(Default)]
pub(crate) struct ChildRequestOutbox {
    /// Keeps a request's event and its end in order.
    order: Mutex<()>,
    announcer: Mutex<Option<Arc<Announcer>>>,
    ended: Mutex<Vec<(String, Owner)>>,
    wake: Notify,
}

impl ChildRequestOutbox {
    fn push(&self, id: String, owner: Owner) {
        if owner.announced {
            self.ended.lock().push((id, owner));
            self.wake.notify_one();
        }
    }

    /// Announce every waiting end. Never call it under the state lock.
    pub(crate) fn flush(&self) {
        let _order = self.order.lock();
        self.flush_in_order();
    }

    fn flush_in_order(&self) {
        let ended = std::mem::take(&mut *self.ended.lock());
        if ended.is_empty() {
            return;
        }
        let Some(announcer) = self.announcer.lock().clone() else {
            return;
        };
        log::info!("[acp] {} subagent request(s) ended", ended.len());
        for (id, owner) in ended {
            announcer.announce(id, owner);
        }
    }

    /// Announce ends as they come, for the drains that do not flush.
    pub(crate) async fn run(self: Arc<Self>) {
        loop {
            self.wake.notified().await;
            self.flush();
        }
    }
}

/// Announce the ends that wait in `state`.
pub(crate) fn flush_child_requests(state: &Mutex<DriverState>) {
    let outbox = state.lock().child_request_outbox();
    outbox.flush();
}

/// Publish child request `id` with `publish`, unless it ended since it was
/// parked. Returns whether it was published.
pub(crate) fn publish_child_request(
    state: &Mutex<DriverState>,
    id: &str,
    publish: impl FnOnce(),
) -> bool {
    let outbox = state.lock().child_request_outbox();
    let _order = outbox.order.lock();
    let open = match state.lock().child_requests.owners.get_mut(id) {
        Some(owner) => {
            owner.announced = true;
            true
        }
        None => false,
    };
    if open {
        publish();
    }
    open
}

#[derive(Default)]
pub(super) struct ChildRequests {
    owners: HashMap<String, Owner>,
    outbox: Arc<ChildRequestOutbox>,
    /// Set only inside [`DriverState::sparing_children`].
    sparing: bool,
    /// Children that stopped working while they had requests.
    stopped: Vec<String>,
}

/// What [`DriverState::end_child_requests`] took out. [`Self::cancel`] ends it
/// outside the state lock.
pub(crate) struct EndedChildRequests {
    permissions: DrainedPermissions,
    questions: Vec<PendingQuestion>,
    elicitations: Vec<PendingElicitation>,
    outbox: Arc<ChildRequestOutbox>,
}

impl EndedChildRequests {
    pub(crate) async fn cancel(self) {
        self.outbox.flush();
        self.permissions.cancel().await;
        for question in self.questions {
            let _ = question.responder.respond(json!({
                "questionId": question.question_id,
                "cancelled": true,
            }));
        }
        for elicitation in self.elicitations {
            let _ = elicitation
                .responder
                .respond(CreateElicitationResponse::new(ElicitationAction::Cancel));
        }
    }
}

/// How one prompt turn ended, for the requests it leaves.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EndedTurn {
    number: u64,
    spares_children: bool,
}

impl DriverState {
    pub(crate) fn child_request_outbox(&self) -> Arc<ChildRequestOutbox> {
        Arc::clone(&self.child_requests.outbox)
    }

    /// Announce the ends of child requests to `sinks`.
    pub(crate) fn announce_child_requests(
        &mut self,
        sinks: Vec<Arc<dyn EventSink>>,
        agent_id: AgentId,
    ) -> Arc<ChildRequestOutbox> {
        *self.child_requests.outbox.announcer.lock() =
            Some(Arc::new(Announcer { sinks, agent_id }));
        self.child_request_outbox()
    }

    /// Give the request just parked as `id` to the native child `asker`.
    /// Returns the child when the request belongs to it: a working child in
    /// the chat's own agent, whose chat is neither closing nor stopping.
    pub(crate) fn own_child_request(
        &mut self,
        id: &str,
        asker: &str,
        kind: ChildRequestKind,
    ) -> Option<String> {
        // Only where the host asked for native subagents: the children a
        // vendor translation makes up keep ending with their turn.
        self.child_requests.outbox.announcer.lock().as_ref()?;
        let route = self.subagents.route(asker)?;
        let root = route.root_session_id.clone();
        let stopping = self.is_turn_active(&root) && !self.is_turn_steerable(&root);
        if !route.in_chat || route.ended || stopping || self.closing.contains_key(&root) {
            return None;
        }
        self.child_requests.owners.insert(
            id.to_string(),
            Owner {
                child: asker.to_string(),
                root,
                kind,
                announced: false,
            },
        );
        Some(asker.to_string())
    }

    /// Whether the drain under way leaves `id` open.
    pub(super) fn spares(&self, id: &str) -> bool {
        (self.child_requests.sparing && self.child_requests.owners.contains_key(id))
            || self.spares_question(id)
    }

    /// The drained requests `ids` ended unanswered.
    pub(super) fn withdraw(&mut self, ids: &[String]) {
        if self.child_requests.owners.is_empty() {
            return;
        }
        for id in ids {
            if let Some((id, owner)) = self.child_requests.owners.remove_entry(id) {
                self.child_requests.outbox.push(id, owner);
            }
        }
    }

    /// Request `id` was answered. The relay announces an answered permission
    /// itself; nothing else would clear the other kinds on other clients.
    pub(super) fn child_request_answered(&mut self, id: &str) {
        if let Some((id, owner)) = self.child_requests.owners.remove_entry(id) {
            if owner.kind != ChildRequestKind::Permission {
                self.child_requests.outbox.push(id, owner);
            }
        }
    }

    /// The agent is gone: `session_closed` and the agent's exit say so.
    pub(super) fn forget_child_requests(&mut self) {
        self.child_requests.owners.clear();
        self.child_requests.stopped.clear();
    }

    /// `child` stopped working. [`Self::end_stopped_child_requests`] ends
    /// what it still asked.
    pub(super) fn child_stopped(&mut self, child: &str) {
        if self
            .child_requests
            .owners
            .values()
            .any(|owner| owner.child == child)
        {
            self.child_requests.stopped.push(child.to_string());
        }
    }

    pub(crate) fn end_stopped_child_requests(&mut self) -> Vec<EndedChildRequests> {
        std::mem::take(&mut self.child_requests.stopped)
            .into_iter()
            .filter_map(|child| self.end_child_requests(&child))
            .collect()
    }

    /// Take out the requests of `child`.
    pub(crate) fn end_child_requests(&mut self, child: &str) -> Option<EndedChildRequests> {
        let ids: Vec<String> = self
            .child_requests
            .owners
            .iter()
            .filter(|(_, owner)| owner.child == child)
            .map(|(id, _)| id.clone())
            .collect();
        if ids.is_empty() {
            return None;
        }
        log::info!(
            "[acp] subagent {} stopped with {} open request(s); cancelling them",
            crate::logging::redact_session_id(child),
            ids.len()
        );
        self.withdraw(&ids);
        let mut permissions = Vec::new();
        let mut questions = Vec::new();
        let mut elicitations = Vec::new();
        for id in ids {
            if let Some(entry) = self.pending_permissions.remove_entry(&id) {
                self.background_commands
                    .permission_cancelled(&entry.1.session_id, &entry.1.tool_call_id);
                permissions.push(entry);
            } else if let Some(question) = self.pending_questions.remove(&id) {
                questions.push(question);
            } else if let Some(elicitation) = self.pending_elicitations.remove(&id) {
                elicitations.push(elicitation);
            }
        }
        Some(EndedChildRequests {
            permissions: DrainedPermissions::new(permissions),
            questions,
            elicitations,
            outbox: self.child_request_outbox(),
        })
    }

    /// Judge the end of turn `number` while it is still active. Child
    /// requests stay only when the agent ended the turn itself.
    pub(crate) fn ended_turn(&self, session_id: &str, number: u64, end: TurnEnd) -> EndedTurn {
        let spares_children = end == TurnEnd::Stopped
            && self.is_turn_steerable(session_id)
            && !self.is_turn_replaced(session_id, number)
            && !self.closing.contains_key(session_id);
        if spares_children {
            let kept = self
                .child_requests
                .owners
                .values()
                .filter(|owner| owner.root == session_id)
                .count();
            if kept > 0 {
                log::info!(
                    "[acp] session {}: {kept} subagent request(s) stay open after the turn",
                    crate::logging::redact_session_id(session_id)
                );
            }
        }
        EndedTurn {
            number,
            spares_children,
        }
    }

    fn sparing_children<T>(
        &mut self,
        session_id: &str,
        turn: EndedTurn,
        drain: impl FnOnce(&mut Self) -> T,
    ) -> T {
        // A cancel or a close may have come since `ended_turn`.
        let cancelled = self.is_turn_active(session_id) && !self.is_turn_steerable(session_id);
        self.child_requests.sparing =
            turn.spares_children && !cancelled && !self.closing.contains_key(session_id);
        let drained = drain(self);
        self.child_requests.sparing = false;
        drained
    }

    pub(crate) fn drain_turn(&mut self, session_id: &str, turn: EndedTurn) -> DrainedPermissions {
        self.sparing_children(session_id, turn, |state| state.drain_session(session_id))
    }

    pub(crate) fn finish_ended_turn(
        &mut self,
        session_id: &str,
        turn: EndedTurn,
    ) -> Option<DrainedPermissions> {
        self.sparing_children(session_id, turn, |state| {
            state.finish_own_turn(session_id, turn.number)
        })
    }

    pub(crate) fn drain_turn_questions(
        &mut self,
        session_id: &str,
        turn: EndedTurn,
    ) -> Vec<PendingQuestion> {
        self.sparing_children(session_id, turn, |state| {
            state.finish_turn_questions(session_id)
        })
    }

    pub(crate) fn drain_turn_elicitations(
        &mut self,
        session_id: &str,
        turn: EndedTurn,
    ) -> Vec<PendingElicitation> {
        self.sparing_children(session_id, turn, |state| {
            state.end_turn_elicitations(session_id)
        })
    }
}
