//! Permission rendezvous (Story 1.7) — server-side ticket table for the
//! human-relayed `request_permission` cap.
//!
//! The ACP `Responder<RequestPermissionResponse>` lives on the per-agent
//! driver thread inside [`crate::acp::manager::AcpManager`] (it is `!Send` and
//! must not cross threads). This module holds ONLY `Send + Sync` relay-side
//! ticket metadata + the rendezvous policy (first-response-wins, TOCTOU
//! re-validation). It never touches the `Responder` directly — it
//! forwards resolution decisions back through [`AcpManager::respond_permission`],
//! which resolves the `Responder` on the driver thread via the existing
//! `AcpCommand` mpsc channel.
//!
//! # Durable tickets
//!
//! A pending permission is durable host state: the session is awaiting input.
//! There is no ticket timeout and no disconnect deny. A ticket ends only by
//!
//! - an answer ([`PermissionRendezvous::try_respond`], first answer wins),
//! - an answer given elsewhere ([`PermissionRendezvous::settle`], used by the
//!   desktop `acp_respond_permission` command), or
//! - a lifecycle release ([`PermissionRendezvous::release_turn`] on turn
//!   end, [`PermissionRendezvous::release_agent_session`] on turn cancel,
//!   [`PermissionRendezvous::release_session`] on session close,
//!   [`PermissionRendezvous::release_agent`] on agent death), called from
//!   [`crate::web::sink::WsRelaySink::emit`] and the ACP manager.
//!
//! Any client may answer by `request_id`, with or without a subscription, for
//! as long as the ticket exists. Answered and released ids are remembered in a
//! bounded tombstone memory, so a later answer reads `already_resolved`.
//!
//! A ticket keeps its original `permission_request` payload, so a client that
//! (re)subscribes gets every still-pending request of the session back
//! ([`PermissionRendezvous::pending_requests`]): the request event is not in
//! the durable log, so neither a snapshot nor a replay past its seq carries it.
//!
//! # Late requests of an ended turn
//!
//! The relay registers a request and a turn end releases the session from
//! separate `emit` calls, so a request's registration can land after its
//! turn's release. A request carries the turn it belongs to (`turnId`), and
//! [`PermissionRendezvous::release_turn`] records the ended turn under the
//! same lock that registration takes: a request of an ended turn is dropped
//! (and remembered as resolved) instead of becoming a ticket nothing releases.
//!
//! Every ticket of a session can be answered at any time and in any order: the
//! agent waits for each of its requests by id, and each screen picks by rules of
//! its own which of them it shows. A lifecycle release drops the tickets whose
//! responders the driver already cancelled: a turn end, a turn cancel or an
//! agent death drops the tickets of that agent, and a session close drops them
//! all. An orchestrated subagent raises its approvals under its chat, as its own
//! agent: those end with the subagent's run, not with the chat's turn.
//!
//! # Wiring
//!
//! [`crate::web::sink::WsRelaySink`] holds an `Option<Arc<PermissionRendezvous>>`.
//! When the relay's `emit` sees an `acp:permission_request` event, it snapshots
//! a ticket here. The `/ws` request handler calls
//! [`PermissionRendezvous::try_respond`] for `respond_permission` frames.
//!
//! # Host tickets
//!
//! Ids namespaced `host:` are consent tickets the host itself raised
//! ([`crate::acp::host_ticket`]). They never enter this table and never
//! reach the agent: [`PermissionRendezvous::answer_host`] resolves them
//! against the host ticket resolver, under its approver rules.
//!
//! # deny == Cancelled
//!
//! The ACP `RequestPermissionOutcome` enum has only `Selected` and `Cancelled`
//! — there is no dedicated "deny" variant. `option_id == None` →
//! `RequestPermissionOutcome::Cancelled`, which the agent treats as denial (the
//! tool call does not execute).

mod child_tickets;
mod elicitations;
mod mcp_installs;
mod outcome;
mod questions;
mod tombstones;
mod turn_watermark;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;
use tracing::warn;

use crate::acp::host_ticket::{is_host_ticket_id, AnswerError, Approver, HostTickets};
use crate::acp::{AcpManager, AgentId};
use crate::browser_automation::core::ports::ConsentOption;
use crate::crew::requests::{may_allow, Sight};
use crate::web::sink::ClientId;
use crate::web::store::unix_ms;

pub use elicitations::ElicitationTickets;
pub use mcp_installs::McpInstallTickets;
pub use outcome::{RespondError, RespondOutcome};
pub use questions::{QuestionRendezvous, QuestionRespondError, QuestionRespondOutcome};
pub use tombstones::RESOLVED_TOMBSTONE_CAPACITY;
pub use turn_watermark::{TurnClaim, TurnWatermark};

use tombstones::Tombstones;

/// A single outstanding permission ticket — relay-side metadata only (never
/// holds the ACP `Responder`).
struct PermissionTicket {
    request_id: String,
    /// Which agent owns the responder (forwarded to
    /// `AcpManager::respond_permission`).
    agent_id: AgentId,
    /// The immutable args snapshot — `options` array from the original
    /// `PermissionRequestEvent` payload. Used for TOCTOU re-validation.
    options: Value,
    /// The original `permission_request` payload, re-delivered to a client
    /// that subscribes while the ticket is pending.
    request: Value,
    /// When it was raised (Unix ms).
    raised_at: u64,
    /// `Some(client)` once a client has won the ticket (first-response-wins);
    /// further responses are `AlreadyResolved` or `Duplicate`.
    resolved_by: Option<ClientId>,
}

impl PermissionTicket {
    /// Why an answer of `client_id` does not count.
    fn refusal(&self, client_id: ClientId, option_id: Option<&str>) -> Option<RespondError> {
        if self.resolved_by == Some(client_id) {
            return Some(RespondError::Duplicate);
        }
        if self.resolved_by.is_some() {
            return Some(RespondError::AlreadyResolved);
        }
        // TOCTOU: an option_id MUST be among the original immutable options.
        // Cancel (option_id=None) is always allowed (the user may dismiss).
        let is_known = option_id.is_none_or(|id| option_id_is_valid(&self.options, id));
        (!is_known).then_some(RespondError::InvalidOption)
    }
}

/// The payloads of `waiting`.
fn requests(waiting: Vec<(u64, Value)>) -> Vec<Value> {
    waiting.into_iter().map(|(_, request)| request).collect()
}

/// How many ended turn ids a session remembers. A late request belongs to
/// the turn that just ended, so a short memory is enough.
const ENDED_TURNS_PER_SESSION: usize = 4;

#[derive(Default)]
struct State {
    /// `session_id → its outstanding tickets`, oldest first. A session has an
    /// entry only while it has a ticket.
    sessions: HashMap<String, Vec<PermissionTicket>>,
    /// `session_id → the latest turn ids released by a turn end`, newest
    /// last. A request of one of these turns is never registered.
    ended_turns: HashMap<String, VecDeque<String>>,
}

impl State {
    /// The ticket `request_id` and the session it belongs to.
    fn ticket(&self, request_id: &str) -> Option<(&str, &PermissionTicket)> {
        self.sessions.iter().find_map(|(session_id, tickets)| {
            let ticket = tickets.iter().find(|one| one.request_id == request_id)?;
            Some((session_id.as_str(), ticket))
        })
    }

    /// Drop the tickets of `session_id` that `ends` names. Returns their ids.
    fn release(
        &mut self,
        session_id: &str,
        ends: impl Fn(&PermissionTicket) -> bool,
    ) -> Vec<String> {
        let Some(tickets) = self.sessions.get_mut(session_id) else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        tickets.retain(|ticket| {
            let ended = ends(ticket);
            if ended {
                ids.push(ticket.request_id.clone());
            }
            !ended
        });
        if tickets.is_empty() {
            self.sessions.remove(session_id);
        }
        ids
    }

    /// Forget `request_id`. Returns whether the id was known.
    fn settle(&mut self, request_id: &str) -> bool {
        let Some((session_id, _)) = self.ticket(request_id) else {
            return false;
        };
        let session_id = session_id.to_string();
        let ids = self.release(&session_id, |ticket| ticket.request_id == request_id);
        !ids.is_empty()
    }

    /// Record that `turn_id` of `session_id` ended.
    fn end_turn(&mut self, session_id: &str, turn_id: &str) {
        let ended = self.ended_turns.entry(session_id.to_string()).or_default();
        if ended.iter().any(|id| id == turn_id) {
            return;
        }
        if ended.len() == ENDED_TURNS_PER_SESSION {
            ended.pop_front();
        }
        ended.push_back(turn_id.to_string());
    }

    /// Whether `turn_id` of `session_id` already ended.
    fn turn_ended(&self, session_id: &str, turn_id: &str) -> bool {
        self.ended_turns
            .get(session_id)
            .is_some_and(|ended| ended.iter().any(|id| id == turn_id))
    }
}

/// Server-side permission rendezvous (Story 1.7).
///
/// Holds the relay-side ticket table keyed by `request_id` (globally unique —
/// safe across agents). The same rendezvous serves the desktop host, the shared-live host, `termul-server`
/// and the browser client.
pub struct PermissionRendezvous {
    state: Mutex<State>,
    /// The ACP manager — used to forward resolution decisions (select/cancel)
    /// back to the agent's `Responder` via the command channel.
    acp: Arc<AcpManager>,
    /// Bounded memory of resolved request ids (`already_resolved` replies).
    /// Lock order: `state` before `resolved`.
    resolved: Mutex<Tombstones>,
    /// Host-originated tickets (desktop only; `None` elsewhere).
    host: Mutex<Option<Arc<HostTickets>>>,
}

impl PermissionRendezvous {
    /// Create a rendezvous bound to an [`AcpManager`].
    #[must_use]
    pub fn new(acp: Arc<AcpManager>) -> Self {
        Self {
            state: Mutex::new(State::default()),
            acp,
            resolved: Mutex::new(Tombstones::new()),
            host: Mutex::new(None),
        }
    }

    /// Attach the host ticket resolver (the desktop's browser consent).
    pub fn set_host_tickets(&self, host: Arc<HostTickets>) {
        *self.host.lock() = Some(host);
    }

    /// The attached host ticket resolver, attaching `make()` when there is
    /// none. Answers reach only the attached one, so every host capability
    /// on `troupe-server` (the browser host, Computer Use) shares it.
    pub fn host_tickets_or_attach(
        &self,
        make: impl FnOnce() -> Arc<HostTickets>,
    ) -> Arc<HostTickets> {
        Arc::clone(self.host.lock().get_or_insert_with(make))
    }

    /// Whether `request_id` names a host ticket rather than an agent's.
    #[must_use]
    pub fn is_host_ticket(request_id: &str) -> bool {
        is_host_ticket_id(request_id)
    }

    /// The session a pending host ticket belongs to.
    #[must_use]
    pub fn host_ticket_session(&self, request_id: &str) -> Option<String> {
        self.host.lock().as_ref()?.session_of(request_id)
    }

    /// The open host tickets of a session, oldest first, as published. A
    /// process without a host resolver has none.
    #[must_use]
    pub fn pending_host_requests(&self, session_id: &str) -> Vec<Value> {
        let host = self.host.lock().clone();
        host.map_or_else(Vec::new, |host| host.pending_requests(session_id))
    }

    /// Answer a host ticket. A process without a host resolver has no host
    /// tickets, so every id reads `NotFound`.
    pub fn answer_host(
        &self,
        approver: Approver,
        request_id: &str,
        option_id: Option<&str>,
    ) -> Result<ConsentOption, AnswerError> {
        let host = self.host.lock().clone();
        host.ok_or(AnswerError::NotFound)?
            .answer(approver, request_id, option_id)
    }

    /// The session id a pending `request_id` belongs to, or `None` if there is
    /// no outstanding ticket for it. Used by the `/ws` `respond_permission`
    /// handler to resolve the calling connection's `ClientId` (a connection may
    /// be subscribed to several sessions; the permission belongs to one).
    #[must_use]
    pub fn session_for_request(&self, request_id: &str) -> Option<String> {
        let state = self.state.lock();
        state
            .ticket(request_id)
            .map(|(session_id, _)| session_id.to_string())
    }

    /// The agent id a pending `request_id` belongs to, or `None` if there is no
    /// outstanding ticket. Used by the `/ws` `respond_permission` handler to
    /// verify the payload's `agentId` matches the ticket's agent (defense in
    /// depth — a client cannot resolve another agent's permission).
    #[must_use]
    pub fn agent_for_request(&self, request_id: &str) -> Option<AgentId> {
        let state = self.state.lock();
        state
            .ticket(request_id)
            .map(|(_, ticket)| ticket.agent_id.clone())
    }

    /// Whether a `request_id` is currently outstanding (test helper).
    #[cfg(test)]
    pub(crate) fn is_outstanding(&self, request_id: &str) -> bool {
        self.state.lock().ticket(request_id).is_some()
    }

    /// Snapshot a `permission_request` event payload into a ticket.
    ///
    /// Called by [`WsRelaySink::emit`] when it sees `acp:permission_request`.
    /// The payload is `{agentId, sessionId, requestId, toolCall, options}`
    /// (events.rs → camelCase wire); it is kept whole so a resubscribing
    /// client can render the request again. A payload without a `requestId`
    /// would collide all such tickets on the empty key, so it is skipped
    /// (`DriverState::register_permission` always mints `perm-{uuid}`; this
    /// only triggers on a dispatcher bug).
    ///
    /// A payload whose `turnId` names a turn that already ended (see
    /// [`Self::release_turn`]) is not registered: the driver cancelled its
    /// responder with the turn, so it is remembered as resolved instead.
    pub fn register_event(&self, payload: &Value) {
        let field = |name: &str| payload.get(name).and_then(Value::as_str);
        let request_id = field("requestId").unwrap_or_default();
        if request_id.is_empty() {
            warn!("[permissions] dropping permission_request with no requestId (dispatcher bug?)");
            return;
        }
        self.insert(
            field("sessionId").unwrap_or_default().to_string(),
            field("turnId")
                .filter(|turn_id| !turn_id.is_empty())
                .filter(|_| !crate::acp::session::child_requests::outlives_turn(payload)),
            PermissionTicket {
                request_id: request_id.to_string(),
                agent_id: AgentId(field("agentId").unwrap_or("unknown").to_string()),
                options: payload.get("options").cloned().unwrap_or(Value::Array(vec![])),
                request: payload.clone(),
                raised_at: unix_ms(),
                resolved_by: None,
            },
        );
    }

    /// Register a ticket from its fields. `options` is the `Value` of the event's
    /// `options` field (array of `{optionId, …}`) — the immutable-args snapshot
    /// for TOCTOU re-validation. The kept request payload is built from the
    /// same fields.
    pub fn register(
        &self,
        request_id: String,
        agent_id: AgentId,
        session_id: String,
        options: Value,
    ) {
        let request = serde_json::json!({
            "agentId": agent_id.0,
            "sessionId": session_id,
            "requestId": request_id,
            "options": options,
        });
        self.insert(
            session_id,
            None,
            PermissionTicket {
                request_id,
                agent_id,
                options,
                request,
                raised_at: unix_ms(),
                resolved_by: None,
            },
        );
    }

    fn insert(&self, session_id: String, turn_id: Option<&str>, ticket: PermissionTicket) {
        if is_host_ticket_id(&ticket.request_id) {
            return;
        }
        let mut state = self.state.lock();
        if turn_id.is_some_and(|turn_id| state.turn_ended(&session_id, turn_id)) {
            warn!(
                "[permissions] dropping a permission_request of an already-ended turn (session {})",
                crate::logging::redact_session_id(&session_id)
            );
            self.resolved.lock().record(&ticket.request_id);
            return;
        }
        state.sessions.entry(session_id).or_default().push(ticket);
    }

    /// The `permission_request` payloads of a session that still wait for an
    /// answer, oldest first. A ticket whose answer is already being forwarded to the
    /// agent is not pending any more and is left out. A subscribing client
    /// installs this list as the session's pending approvals.
    #[must_use]
    pub fn pending_requests(&self, session_id: &str) -> Vec<Value> {
        requests(self.waiting(session_id))
    }

    /// [`Self::pending_requests`], each with when it was raised (Unix ms).
    #[must_use]
    pub fn waiting(&self, session_id: &str) -> Vec<(u64, Value)> {
        let state = self.state.lock();
        let tickets = state.sessions.get(session_id).into_iter().flatten();
        tickets
            .filter(|ticket| ticket.resolved_by.is_none())
            .map(|ticket| (ticket.raised_at, ticket.request.clone()))
            .collect()
    }

    /// The rejection for a `request_id` with no outstanding ticket: a recently
    /// resolved one is `AlreadyResolved`, anything else `NotFound`.
    fn missing_ticket_error(&self, request_id: &str) -> RespondError {
        if self.resolved.lock().contains(request_id) {
            RespondError::AlreadyResolved
        } else {
            RespondError::NotFound
        }
    }

    /// Who answered a recently resolved `request_id`, when an external actor
    /// (such as a Troupe MCP client) recorded its name.
    #[must_use]
    pub fn resolved_by(&self, request_id: &str) -> Option<String> {
        self.resolved
            .lock()
            .answered_by(request_id)
            .map(str::to_string)
    }

    /// Attempt to resolve a ticket with a client's response (first-response-wins).
    ///
    /// On success (`Resolved`), the response is forwarded to
    /// [`AcpManager::respond_permission`] (resolves the agent's `Responder`).
    /// On rejection, the caller maps the [`RespondError`] to a WS `err.code`.
    pub async fn try_respond(
        &self,
        client_id: ClientId,
        request_id: &str,
        option_id: Option<&str>,
    ) -> Result<RespondOutcome, RespondError> {
        self.try_respond_seeing(client_id, request_id, option_id, None, Sight::Card(None))
            .await
            .map(|_| RespondOutcome::Resolved)
    }

    /// Resolve a ticket like [`Self::try_respond`] for somebody who does not
    /// have the card of the request, so a yes does not count where it takes
    /// one. It records an optional external answerer name for late-click
    /// attribution and returns the resolved ticket's `(agent_id, session_id)`
    /// so callers can notify subscribed surfaces.
    pub async fn try_respond_as(
        &self,
        client_id: ClientId,
        request_id: &str,
        option_id: Option<&str>,
        answered_by: Option<String>,
    ) -> Result<(AgentId, String), RespondError> {
        let answered = self.try_respond_seeing(client_id, request_id, option_id, answered_by, Sight::Title).await?;
        if let Some(store) = crate::crew::installed() { store.requests.was_not_read(request_id); }
        Ok(answered)
    }

    /// [`Self::try_respond_as`] for somebody with that `sight` of the request.
    pub async fn try_respond_seeing(
        &self,
        client_id: ClientId,
        request_id: &str,
        option_id: Option<&str>,
        answered_by: Option<String>,
        sight: Sight<'_>,
    ) -> Result<(AgentId, String), RespondError> {
        // 0. What a yes lets out is looked at before the ticket is claimed, so
        //    one that does not count takes nothing from the next one.
        let may_be_yes = {
            let state = self.state.lock();
            let ticket = state.ticket(request_id);
            ticket.is_some_and(|(_, ticket)| {
                ticket.refusal(client_id, option_id).is_none()
                    && may_allow(&ticket.options, option_id)
            })
        };
        if let Some(store) = crate::crew::installed().filter(|_| may_be_yes) {
            let seen = store.requests.is_seen(request_id, sight).await;
            seen.map_err(RespondError::Unseen)?;
        }
        // 1. Validate and claim the ticket (single-use) under one lock: TOCTOU
        //    re-check, first-wins and duplicate detection.
        let (agent_id, session_id) = {
            let mut state = self.state.lock();
            let found = state.sessions.iter_mut().find_map(|(session_id, tickets)| {
                let ticket = tickets
                    .iter_mut()
                    .find(|one| one.request_id == request_id)?;
                Some((session_id, ticket))
            });
            let Some((session_id, ticket)) = found else {
                drop(state);
                return Err(self.missing_ticket_error(request_id));
            };
            if let Some(refusal) = ticket.refusal(client_id, option_id) {
                return Err(refusal);
            }
            ticket.resolved_by = Some(client_id);
            (ticket.agent_id.clone(), session_id.clone())
        };

        // 2. Forward to the agent (resolves the `Responder` on the driver thread).
        //    T1.3: the agent-side driver loop returns `Err("unknown permission
        //    request: {id}")` when `take_permission` finds no outstanding
        //    `Responder` for this `request_id` (resolved concurrently / drained
        //    on a turn-complete / agent-disconnect race). Map that to `stale` so
        //    the browser's optimistic-restore (`acp-store.ts`) re-shows the
        //    permission rather than falsely reporting success. Other errors
        //    (e.g. `"unknown agent: …"` — the agent is gone entirely and its
        //    `Responder`s were already resolved `Cancelled` by the disconnect
        //    teardown) are logged-and-continued: the agent-side state is
        //    already consistent, so reporting success to the browser is safe.
        let outcome = option_id.map(str::to_string);
        if let Err(e) = self
            .acp
            .respond_permission(&agent_id, request_id.to_string(), outcome)
            .await
        {
            if let Some(store) = crate::crew::installed() {
                if store.requests.expire(&[request_id.to_string()]).is_err() {
                    warn!("[crew-approvals] failed handoff expiry could not be saved");
                }
            }
            if e.contains("unknown permission request") {
                warn!(
                    "[permissions] respond_permission {request_id} — agent has no outstanding request: {e}"
                );
                // The agent already resolved it elsewhere: this answer is
                // `stale`, and remembering the ticket makes any LATER answer
                // read `already_resolved`.
                self.settle(request_id);
                return Err(RespondError::NotFound);
            }
            warn!("[permissions] respond_permission {request_id} failed: {e}");
        }

        // 3. Evict the resolved ticket (remembering it, so a later answer reads
        //    `already_resolved`).
        self.settle_with_by(request_id, answered_by);
        Ok((agent_id, session_id))
    }

    fn settle_with_by(&self, request_id: &str, answered_by: Option<String>) {
        let mut state = self.state.lock();
        if state.settle(request_id) {
            self.resolved.lock().record_with_by(request_id, answered_by);
        }
    }

    /// Mark a permission as resolved elsewhere: drop its ticket and remember
    /// its id so a later answer reads `already_resolved`. Idempotent; an id the rendezvous
    /// never saw is ignored.
    pub fn settle(&self, request_id: &str) {
        self.settle_with_by(request_id, None);
    }

    /// Drop every ticket of a session whose turn ended or that closed. The
    /// driver already cancelled the
    /// parked responders; later answers read `already_resolved`. Returns how
    /// many tickets were released.
    pub fn release_session(&self, session_id: &str) -> usize {
        let mut state = self.state.lock();
        let released = state.release(session_id, |_| true);
        let mut resolved = self.resolved.lock();
        for id in &released {
            resolved.record(id);
        }
        released.len()
    }

    /// Drop the tickets `agent_id` raised in `session_id`, and only those: a
    /// turn of that agent was cancelled. An orchestrated subagent raises its
    /// approvals under its chat's session as its own agent; they belong to
    /// its run, not to the chat's turn, and stay until the run's agent goes.
    /// Returns how many tickets were released.
    pub fn release_agent_session(&self, session_id: &str, agent_id: &AgentId) -> usize {
        let mut state = self.state.lock();
        let released = state.release(session_id, |ticket| ticket.agent_id == *agent_id);
        let mut resolved = self.resolved.lock();
        for id in &released {
            resolved.record(id);
        }
        released.len()
    }

    /// Drop the tickets of a session whose turn `turn_id` ended: those of
    /// `agent_id`, the agent whose turn it was (see
    /// [`Self::release_agent_session`]), or all of them when the turn end
    /// names no agent. The turn is remembered as ended under the same lock,
    /// so a request of that turn registered afterwards is dropped rather
    /// than kept as a ticket nothing releases. Returns how many tickets were
    /// released.
    pub fn release_turn(
        &self,
        session_id: &str,
        turn_id: &str,
        agent_id: Option<&AgentId>,
    ) -> usize {
        let mut state = self.state.lock();
        state.end_turn(session_id, turn_id);
        let released = state.release_turn_scoped(session_id, agent_id);
        let mut resolved = self.resolved.lock();
        for id in &released {
            resolved.record(id);
        }
        released.len()
    }

    /// Forget the ended turns of a disposed session (its tickets are released
    /// by [`Self::release_session`]).
    pub fn forget_session(&self, session_id: &str) {
        self.state.lock().ended_turns.remove(session_id);
    }

    /// Drop every ticket of an agent that disconnected, crashed or was killed,
    /// and only its own: those of another agent in the same session (a chat and
    /// its orchestrated subagent) stay. Returns how many tickets were released.
    pub fn release_agent(&self, agent_id: &AgentId) -> usize {
        let mut state = self.state.lock();
        let sessions: Vec<String> = state.sessions.keys().cloned().collect();
        let mut resolved = self.resolved.lock();
        let mut count = 0;
        for session_id in sessions {
            let released = state.release(&session_id, |ticket| ticket.agent_id == *agent_id);
            for id in &released {
                resolved.record(id);
            }
            count += released.len();
        }
        count
    }
}

/// Whether `option_id` appears in the immutable `options` snapshot's
/// `optionId` fields (TOCTOU re-validation).
///
/// `options` is the JSON `Value` of the `PermissionRequestEvent.options` array
/// (each element is `{optionId, name, kind, …}` per the ACP schema). We check
/// membership by `optionId` string equality so the relay does not need to
/// deserialize the full ACP `PermissionOption` struct.
fn option_id_is_valid(options: &Value, option_id: &str) -> bool {
    options.as_array().is_some_and(|arr| {
        arr.iter().any(|opt| {
            opt.get("optionId")
                .and_then(Value::as_str)
                .is_some_and(|id| id == option_id)
        })
    })
}

impl Default for PermissionRendezvous {
    fn default() -> Self {
        // `Default` is used by tests that don't exercise the agent path; a
        // no-op `AcpManager` (empty sinks) suffices for relay-side unit tests.
        Self::new(Arc::new(AcpManager::new(vec![])))
    }
}

#[cfg(test)]
mod durable_tests;
#[cfg(test)]
mod pending_tests;
#[cfg(test)]
mod question_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tickets_props_tests;
