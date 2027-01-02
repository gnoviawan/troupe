//! `openHistorySession` (`slices/session.ts`): reopen a chat from its
//! durable history. The transcript shows at once from the payload; then the
//! chat gets a live agent and its session back through `session/load` or
//! `session/resume`, or attaches to a turn the host still runs.
//!
//! Each wait is an effect: the payload read (`readSessionPayload`), the
//! agent (`ensureLiveAgent`), the reopen call (`loadSession`,
//! `resumeSession`) and the end of the replay window (`endReplay`). The
//! action answers `actionResolved` with null, or `actionRejected`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::create::select_mcp_servers;
use super::effect::error_text;
use super::ensure::{Caller, EnsureOptions, Holder};
use super::history_install::{Installed, resume_misses_session};
use super::host_error::{HostError, SIGNED_OUT};
use super::import::RequestId;
use super::older_band::does_read_on;
use super::session::RESUME_FAILED_PREFIX;
use super::types::{Replaying, SessionStatus};
use super::window::PayloadRead;
use super::{Effect, State, js};

/// Names one history open.
pub type OpenId = u64;

pub(super) const SOURCE: &str = "acp.openHistorySession";

/// `OpenHistoryOptions`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenHistoryOptions {
    /// Reload: never reuse the agent the chat ran on.
    #[serde(default)]
    pub force_new_agent: bool,
    /// Start no agent. The chat is live again only when an agent on the host has it. With none
    /// it shows its history and stays stopped.
    #[serde(default)]
    pub attach_only: bool,
    /// The chat goes on from others: read only the newest of them now, and each one before it when
    /// the reader gets there.
    #[serde(default)]
    pub one_earlier: bool,
    /// The MCP servers to reopen with; `None` picks the registry's.
    #[serde(default)]
    pub mcp_servers: Option<Vec<Value>>,
}

/// The arguments of `openHistorySession`, then the app's request id.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct OpenHistoryRequest(
    pub String,
    #[serde(default)] pub Option<OpenHistoryOptions>,
    #[serde(default)] pub RequestId,
);

/// `decideResume`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    Local,
    Load,
    Resume,
}

/// Who waits on an open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OpenWaiter {
    /// The user's action, by the app's request id.
    Action(RequestId),
    /// A `createSession` the host answered from its records.
    Create(super::create::CreateId),
    /// A switched chat's reopen, redirected to the session it continues in.
    Redirect(OpenId),
    /// A reload or crashed-chat Retry of the session.
    Restart(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Open {
    pub(crate) session_id: String,
    generation: u64,
    pub(super) options: OpenHistoryOptions,
    waiters: Vec<OpenWaiter>,
    /// The index held the chat when the open began, so its row going away
    /// meanwhile is a delete.
    was_indexed: bool,
    pub(crate) payload: Value,
    /// The payload starts at the conversation head (not a tail cut mid-turn).
    head_anchored: bool,
    turn_live: bool,
    /// The host refused the reopen: another agent works on the chat.
    owner_refused: bool,
    keep_error: bool,
    owner_connected: bool,
    /// The host was asked which agent has the chat, and what it answered.
    owner_asked: bool,
    pub(super) owner: Option<String>,
    /// It could not say.
    pub(super) list_failed: bool,
    /// Agents that went away since the open began: an older answer of the host may still name them.
    pub(super) disconnected: BTreeSet<String>,
    /// The agent configs were read again for this open.
    configs_read: bool,
    /// The turn that began in the chat's log while the open ran, unless it is over: its id,
    /// or none when its prompt named none.
    begun: Option<Option<String>>,
    /// A turn ended in the log while the open ran: the one the transcript shows is over.
    ended: bool,
    live_agent: String,
    /// `hostReportSeq()` when the agent was looked for.
    pub(super) report_seq: u64,
    capabilities: Value,
    /// The session's controls before the reopen call.
    baseline: Option<[Value; 3]>,
    /// The model and values the chat last ran on.
    pub(super) selection: Option<super::switch::LauncherPicks>,
}

impl Open {
    /// A crew member works in the chat: its agent and its model are the host's to choose.
    pub(super) fn of_crew(&self) -> bool {
        self.payload.pointer("/metadata/crew") == Some(&json!(true))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HistoryBook {
    seq: OpenId,
    pub(super) opens: BTreeMap<OpenId, Open>,
    /// The open in flight per session.
    by_session: BTreeMap<String, OpenId>,
    /// Per session, the reopen generation (`sessionReopenGenerations`): a
    /// newer open, a delete or a new session makes an older open's late
    /// answers moot.
    generations: BTreeMap<String, u64>,
    /// Sessions whose queued prompt goes out once the step ends.
    pub(crate) flush: Vec<String>,
    /// Creates whose looked-up session opened, answered once the step ends.
    pub(crate) created: Vec<(super::create::CreateId, String)>,
    /// Per open, the switch marker chain its reopen walks.
    pub(crate) walks: BTreeMap<OpenId, super::reopen_switch::Walk>,
    /// Opens redirected to their continuation, answered once its queue
    /// flushed.
    pub(crate) redirected: Vec<OpenId>,
    pub(super) accounts: super::account_scope::AccountScope,
    pub(super) opencode_deletes: super::opencode_sessions::DeleteChoices,
}

impl HistoryBook {
    /// A prompt, of turn `turn_id` when it names one, came in the log of `session_id`, which may be opening.
    pub(crate) fn turn_began(&mut self, session_id: &str, turn_id: Option<&str>) {
        if let Some(open) = self.by_session.get(session_id).and_then(|id| self.opens.get_mut(id)) {
            open.begun = Some(turn_id.map(str::to_owned));
        }
    }

    pub(crate) fn turn_ended(&mut self, session_id: &str) {
        if let Some(open) = self.by_session.get(session_id).and_then(|id| self.opens.get_mut(id)) {
            open.begun = None;
            open.ended = true;
        }
    }

    /// `openingHistoryIds`: an open of the session is in flight.
    pub(crate) fn opening(&self, session_id: &str) -> bool {
        self.by_session.contains_key(session_id)
    }
}

impl State {
    /// An open of the session from its history is in flight (`openingHistoryIds`).
    #[must_use]
    pub fn history_opening(&self, session_id: &str) -> bool {
        self.book.history.opening(session_id)
    }

    /// Every session an open from its history is in flight for (`openingHistoryIds`).
    pub fn history_opening_ids(&self) -> impl Iterator<Item = &str> {
        self.book.history.by_session.keys().map(String::as_str)
    }

    /// The session's current reopen generation (`sessionReopenGenerations`).
    #[must_use]
    pub fn history_reopen_generation(&self, session_id: &str) -> u64 {
        self.reopen_generation(session_id)
    }

    /// The open is walking the sources of the chat it reopens
    /// (`respliceLiveSwitchTarget`).
    #[must_use]
    pub fn history_resplicing_switch(&self, open: OpenId) -> bool {
        matches!(
            self.book.history.walks.get(&open),
            Some(super::reopen_switch::Walk::Resplice(_))
        )
    }
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|value| !value.is_null())
}

pub(super) fn text(value: &Value, key: &str) -> Option<String> {
    field(value, key)
        .filter(|value| js::truthy(value))
        .map(|value| js::string_of(Some(value)))
}

/// `isReopenTurnActiveError`.
fn turn_active(error: &HostError) -> bool {
    error_text(error).contains("ACP_REOPEN_TURN_ACTIVE")
}

/// `isSessionOwnedByOtherError`: a turn started on another agent since the history was read.
fn owned_by_other(error: &HostError) -> bool {
    error_text(error).contains("ACP_SESSION_OWNED_BY_OTHER")
}

/// The live agent an `ACP_SESSION_OWNED_BY_OTHER` refusal names: it runs the chat's turn.
fn owner_named(error: &HostError) -> Option<String> {
    let text = error_text(error);
    let (_, refusal) = text.split_once("ACP_SESSION_OWNED_BY_OTHER")?;
    let (_, owner) = refusal.split_once("owned by live agent ")?;
    owner.split_whitespace().next().map(str::to_owned)
}

impl State {
    fn reopen_generation(&self, session_id: &str) -> u64 {
        self.book
            .history
            .generations
            .get(session_id)
            .copied()
            .unwrap_or(0)
    }

    /// `invalidateSessionReopen`: an open in flight stops at its next step.
    pub(crate) fn invalidate_session_reopen(&mut self, session_id: &str) {
        *self
            .book
            .history
            .generations
            .entry(session_id.to_owned())
            .or_default() += 1;
    }

    /// The open still owns its session: not superseded and not deleted.
    pub(crate) fn open_current(&self, open: &Open) -> bool {
        let indexed = || {
            self.session_index
                .iter()
                .any(|entry| entry.get("id").and_then(Value::as_str) == Some(&open.session_id))
        };
        self.reopen_generation(&open.session_id) == open.generation
            && (!open.was_indexed || indexed())
    }

    pub(crate) fn open_of(&self, id: OpenId) -> Option<&Open> {
        self.book.history.opens.get(&id)
    }

    /// `openHistorySession`.
    pub(crate) fn open_history_session(
        &mut self,
        request: OpenHistoryRequest,
        fx: &mut Vec<Effect>,
    ) {
        let OpenHistoryRequest(session_id, options, request) = request;
        // A live chat is already usable.
        if self.sessions.get(&session_id).is_some_and(|session| {
            !matches!(session.status, SessionStatus::Closed | SessionStatus::Error)
        }) {
            return fx.push(Effect::ActionResolved {
                request,
                value: Value::Null,
            });
        }
        self.open_history_for(session_id, options, OpenWaiter::Action(request), fx);
    }

    /// `createSession` was answered from the host's records: open the
    /// session it names from history, then answer the create.
    pub(crate) fn open_looked_up_session(
        &mut self,
        session_id: String,
        create: super::create::CreateId,
        fx: &mut Vec<Effect>,
    ) {
        if self.sessions.get(&session_id).is_some_and(|session| {
            !matches!(session.status, SessionStatus::Closed | SessionStatus::Error)
        }) {
            return self.book.history.created.push((create, session_id));
        }
        self.open_history_for(session_id, None, OpenWaiter::Create(create), fx);
    }

    pub(crate) fn open_history_for(
        &mut self,
        session_id: String,
        options: Option<OpenHistoryOptions>,
        waiter: OpenWaiter,
        fx: &mut Vec<Effect>,
    ) {
        if let Some(id) = self.begin_open(&session_id, options, vec![waiter]) {
            fx.push(Effect::ReadSessionPayload {
                session_id,
                read: PayloadRead::HistoryTail(id),
            });
        }
    }

    /// A new open of the session; `None` when `waiters` joined the one in flight.
    pub(super) fn begin_open(
        &mut self,
        session_id: &str,
        options: Option<OpenHistoryOptions>,
        waiters: Vec<OpenWaiter>,
    ) -> Option<OpenId> {
        let session_id = session_id.to_owned();
        let current = self.reopen_generation(&session_id);
        let book = &mut self.book.history;
        if let Some(open) = book
            .by_session
            .get(&session_id)
            .and_then(|id| book.opens.get_mut(id))
            .filter(|open| open.generation == current)
        {
            // Who wants to write needs an agent, also in an open that began without one.
            open.options.attach_only &= options.is_some_and(|options| options.attach_only);
            open.waiters.extend(waiters);
            return None;
        }
        self.invalidate_session_reopen(&session_id);
        let was_indexed = self
            .session_index
            .iter()
            .any(|entry| entry.get("id").and_then(Value::as_str) == Some(&session_id));
        let mut options = options.unwrap_or_default();
        // A Retry and a move to another account know nothing of the chats before this one. What was
        // read piece by piece stays that way.
        options.one_earlier |= self.agent_switches.get(&session_id).is_some_and(|switches| switches.iter().any(does_read_on));
        let book = &mut self.book.history;
        book.seq += 1;
        let id = book.seq;
        book.by_session.insert(session_id.clone(), id);
        book.opens.insert(
            id,
            Open {
                session_id: session_id.clone(),
                generation: current + 1,
                options,
                waiters,
                was_indexed,
                payload: Value::Null,
                head_anchored: true,
                turn_live: false,
                owner_refused: false,
                keep_error: false,
                owner_connected: false,
                owner_asked: false,
                owner: None,
                list_failed: false,
                configs_read: false,
                begun: None,
                ended: false,
                live_agent: String::new(),
                report_seq: 0,
                capabilities: Value::Null,
                baseline: None,
                disconnected: Default::default(),
                selection: None,
            },
        );
        Some(id)
    }

    /// The open is over: its callers get the outcome, and a prompt queued
    /// meanwhile goes out.
    pub(crate) fn finish_open(
        &mut self,
        id: OpenId,
        error: Option<HostError>,
        fx: &mut Vec<Effect>,
    ) {
        let book = &mut self.book.history;
        let Some(open) = book.opens.remove(&id) else {
            return;
        };
        if book.by_session.get(&open.session_id) == Some(&id) {
            book.by_session.remove(&open.session_id);
            book.flush.push(open.session_id.clone());
        }
        for waiter in open.waiters {
            match (waiter, &error) {
                (OpenWaiter::Action(request), None) => fx.push(Effect::ActionResolved {
                    request,
                    value: Value::Null,
                }),
                (OpenWaiter::Action(request), Some(error)) => fx.push(Effect::ActionRejected { message: super::effect::error_text(error), request: Some(request) }),
                (OpenWaiter::Create(create), None) => {
                    let opened = (create, open.session_id.clone());
                    self.book.history.created.push(opened);
                }
                (OpenWaiter::Create(create), Some(error)) => {
                    self.on_create_failed(create, error.clone(), fx);
                }
                (OpenWaiter::Redirect(open), error) => self.on_redirect_opened(open, error, fx),
                (OpenWaiter::Restart(restart), error) => self.book.restarts.done.push((restart, error.clone())),
            }
        }
    }

    /// Every open ends as failed, whatever it waits for, and so does every read of an older page.
    /// The chats stay as they are and can be opened again.
    pub(crate) fn end_history_opens(&mut self, message: String, fx: &mut Vec<Effect>) {
        self.book.loading_older.clear();
        // The next open must not wait for an agent start that is not answered either.
        self.book.ensure.forget_in_flight();
        // Without its walk, an open does not go on when the one it was redirected to fails.
        self.book.history.walks.clear();
        self.book.switch.not_followed.clear();
        let ids: Vec<OpenId> = self.book.history.opens.keys().copied().collect();
        for id in ids {
            let Some(session_id) = self.open_of(id).map(|open| open.session_id.clone()) else {
                continue;
            };
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.replaying = Some(None);
                if session.status == SessionStatus::Closed {
                    self.clear_dead_turn(&session_id);
                }
            }
            self.finish_open(id, Some(HostError::new(message.clone(), None)), fx);
        }
        // A queued prompt waits for the next open, not for the computer that was left.
        self.book.history.flush.clear();
    }

    /// `withSessionResumeError`, then the open fails with the same error.
    pub(super) fn fail_open(&mut self, id: OpenId, error: &HostError, fx: &mut Vec<Effect>) {
        let Some(session_id) = self.open_of(id).map(|open| open.session_id.clone()) else {
            return;
        };
        let text = error_text(error);
        self.note_reopen_failure(&session_id, error);
        if let Some(session) = self.sessions.get_mut(&session_id) {
            let shown = if error.is(&SIGNED_OUT) {
                SIGNED_OUT
                    .iter()
                    .find_map(|(_, tag)| error.message.strip_prefix(&format!("{tag}: ")))
                    .unwrap_or(&error.message)
                    .to_owned()
            } else {
                text.clone()
            };
            session.replaying = Some(None);
            session.last_error = Some(Some(format!("{RESUME_FAILED_PREFIX}{shown}")));
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
        self.finish_open(id, Some(error.clone()), fx);
    }

    /// The payload read is over: show the transcript, then look for the
    /// chat's agent.
    pub(crate) fn on_history_payload(
        &mut self,
        id: OpenId,
        outcome: Result<Option<Value>, String>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(open) = self.open_of(id) else {
            return;
        };
        let session_id = open.session_id.clone();
        if self.reopen_generation(&session_id) != open.generation {
            return self.finish_open(id, None, fx);
        }
        let payload = match outcome {
            Err(message) => return self.finish_open(id, Some(HostError::new(message, None)), fx),
            Ok(None) => {
                let message = format!("no persisted history for {session_id}");
                return self.finish_open(id, Some(HostError::new(message, None)), fx);
            }
            Ok(Some(payload)) => payload,
        };
        self.install_opened(id, session_id, payload, true, fx);
    }

    /// The answer to a history open's tail read. A tail shorter than the
    /// limit holds the whole conversation; a missing or failed tail reads the
    /// whole payload instead.
    pub(crate) fn on_history_tail(
        &mut self,
        id: OpenId,
        outcome: Result<Option<Value>, String>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(open) = self.open_of(id) else {
            return;
        };
        let session_id = open.session_id.clone();
        if self.reopen_generation(&session_id) != open.generation {
            return self.finish_open(id, None, fx);
        }
        let payload = match outcome {
            Ok(payload) => payload,
            Err(message) => {
                fx.push(Effect::warn(
                    "acp.openHistorySession.tailFetch",
                    format!("Tail fetch failed for session {session_id}, falling back to full load: {message}"),
                ));
                None
            }
        };
        let anchored = |payload: &Value| {
            payload
                .get("messages")
                .and_then(Value::as_array)
                .is_none_or(|messages| messages.len() < super::window::HISTORY_TAIL_MESSAGES)
        };
        // A switched chat's bands are spliced edge to edge: a cut tail would leave the
        // messages between them unreachable by scroll-up.
        match payload.filter(|payload| anchored(payload) || !self.reopen_splices(&session_id, payload)) {
            Some(payload) => {
                let head_anchored = anchored(&payload);
                self.install_opened(id, session_id, payload, head_anchored, fx);
            }
            None => fx.push(Effect::ReadSessionPayload {
                session_id,
                read: PayloadRead::History(id),
            }),
        }
    }

    fn install_opened(
        &mut self,
        id: OpenId,
        session_id: String,
        payload: Value,
        head_anchored: bool,
        fx: &mut Vec<Effect>,
    ) {
        // The host just served this history, which is all the durability probe asks.
        // React's read caches the payload, so its trim never probes after an open.
        self.book.durable_history.insert(session_id.clone());
        let Some(installed) = self.install_history(&session_id, &payload, head_anchored, fx) else {
            let message = format!("unreadable history for {session_id}");
            return self.finish_open(id, Some(HostError::new(message, None)), fx);
        };
        let Installed {
            turn_live,
            keep_error,
            band,
        } = installed;
        let selection = self.reopened_selection(&session_id);
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.selection = selection;
            open.payload = payload;
            open.head_anchored = head_anchored;
            open.turn_live = turn_live;
            open.keep_error = keep_error;
        }
        self.redirect_switched_reopen(id, band, fx);
    }

    /// Resolve the agent the chat reopens on: the persisted one when it
    /// still runs the turn, else whatever `ensureLiveAgent` gives.
    pub(crate) fn find_history_agent(&mut self, id: OpenId, fx: &mut Vec<Effect>) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            return self.finish_open(id, None, fx);
        }
        let meta = open.payload.get("metadata").cloned().unwrap_or(Value::Null);
        let persisted = js::string_of(meta.get("agentId"));
        let force = open.options.force_new_agent;
        // The host moves the chats of Crew between agents by itself, so only its list says who runs one.
        let asks_first = open.of_crew() || open.options.attach_only || open.owner_refused;
        // The persisted agent, still connected, may still run the turn. Where the host's list comes
        // first, that is so only when there is none.
        let may_run = if asks_first { open.list_failed && !open.owner_refused } else { !open.owner_asked };
        let runs_turn = !force
            && may_run
            && open.turn_live
            && self.agent_status.get(&persisted) == Some(&json!("connected"));
        // Any other agent may have the chat: another device started it, or this app did before it
        // was loaded again. Taking the chat away would stop the commands it left running.
        if !force
            && !runs_turn
            && !open.owner_asked
            && (open.options.attach_only || (text(&meta, "agentConfigId").is_some() && text(&meta, "cwd").is_some()))
        {
            let report_seq = self.book.report_seq;
            if let Some(open) = self.book.history.opens.get_mut(&id) {
                open.owner_asked = true;
                open.report_seq = report_seq;
            }
            return fx.push(Effect::ListHostAgents { open: id });
        }
        let owner_connected = runs_turn || open.owner.is_some();
        // After a refusal it is the agent this open started, which a chat holds and no start reuses.
        let own = if open.owner_refused { open.live_agent.clone() } else { persisted };
        let agent_id = open.owner.unwrap_or(own);
        // A message that waits for the chat needs an agent after all.
        let only_attaches = open.options.attach_only && self.queued_to_go(&open.session_id) == 0;
        // Another device added the agent, or the list is still on its way.
        if !owner_connected
            && !only_attaches
            && !open.owner_refused
            && !open.configs_read
            && let Some(config_id) = text(&meta, "agentConfigId")
            && super::spawn_env::find_stored_agent_config(&self.agent_configs, &config_id).is_none()
        {
            if let Some(open) = self.book.history.opens.get_mut(&id) {
                open.configs_read = true;
            }
            fx.push(Effect::info(
                SOURCE,
                format!("Agent config {config_id} of session {} is not here; reading the configs again", open.session_id),
            ));
            return fx.push(Effect::ReadAgentConfigs { open: id });
        }
        if !owner_connected
            && let (Some(config_id), Some(_)) = (text(&meta, "agentConfigId"), text(&meta, "cwd"))
            && self.hold_for_accounts(id, &open.session_id, &config_id, fx)
        {
            return;
        }
        if open.turn_live && !owner_connected {
            fx.push(Effect::warn(
                SOURCE,
                format!(
                    "Session {} persisted a live turn but no owning agent is connected; clearing the dead turn and reopening normally",
                    open.session_id
                ),
            ));
            self.clear_dead_turn(&open.session_id);
        }
        if force
            && self
                .sessions
                .get(&open.session_id)
                .is_some_and(|session| session.active_turn || session.open_turn_id.is_some())
        {
            self.clear_dead_turn(&open.session_id);
        }
        let report_seq = self.book.report_seq;
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.owner_connected = owner_connected;
            open.live_agent = agent_id;
            if open.owner.is_none() {
                open.report_seq = report_seq;
            }
        }
        if only_attaches && !owner_connected {
            return self.finish_open(id, None, fx);
        }
        let config_id = text(&meta, "agentConfigId");
        let cwd = text(&meta, "cwd");
        match (owner_connected, config_id, cwd) {
            (false, Some(config_id), Some(cwd)) if !open.owner_refused => {
                // `readReuseScope`: a chat with its own Account gets an agent keyed to it.
                let scope = self.reopen_scope(&config_id, &open.session_id);
                let options = EnsureOptions {
                    silent: true,
                    surface_definite: true,
                    project_id: text(&meta, "projectId"),
                    session_id: scope,
                    holder: Some(Holder::Chat),
                    ..EnsureOptions::default()
                };
                self.ensure_live_agent(&config_id, &cwd, options, Caller::HistoryOpen(id), fx);
            }
            _ => self.reopen_history(id, fx),
        }
    }

    /// `ensureLiveAgent` answered the open.
    pub(crate) fn on_history_agent(
        &mut self,
        id: OpenId,
        outcome: Result<Option<String>, HostError>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(open) = self.open_of(id) else {
            return;
        };
        if !self.open_current(open) {
            return self.finish_open(id, None, fx);
        }
        match outcome {
            Err(error) => self.fail_open(id, &error, fx),
            Ok(Some(agent_id)) => {
                if let Some(open) = self.book.history.opens.get_mut(&id) {
                    open.live_agent = agent_id;
                }
                self.reopen_history(id, fx);
            }
            Ok(None) if open.options.force_new_agent => {
                let error =
                    HostError::new("Could not start a new agent for this chat.".into(), None);
                self.fail_open(id, &error, fx);
            }
            Ok(None) => self.reopen_history(id, fx),
        }
    }

    /// Attach to the running turn, or bring the session back on the agent.
    fn reopen_history(&mut self, id: OpenId, fx: &mut Vec<Effect>) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            return self.finish_open(id, None, fx);
        }
        let session_id = open.session_id.clone();
        let live = open.live_agent.clone();
        let connected = self.agent_status.get(&live) == Some(&json!("connected"));
        if !open.options.force_new_agent && open.owner_connected && (open.turn_live || open.owner_refused) {
            if connected {
                let began = self.shows_begun_turn(&open);
                return self.attach_live_turn(id, open.turn_live || began, fx);
            }
            fx.push(Effect::warn(
                SOURCE,
                format!(
                    "Session {session_id} turn owner {live} disconnected during reopen; clearing the dead turn and reopening normally"
                ),
            ));
            self.clear_dead_turn(&session_id);
        }
        let capabilities = self
            .agents
            .get(&live)
            .and_then(|agent| field(agent, "capabilities"))
            .cloned()
            .unwrap_or(Value::Null);
        let strategy = match (&capabilities, connected) {
            (Value::Null, _) | (_, false) => Strategy::Local,
            (caps, true)
                if caps
                    .pointer("/sessionCapabilities/resume")
                    .is_some_and(|r| !r.is_null()) =>
            {
                Strategy::Resume
            }
            (caps, true) if caps.get("loadSession") == Some(&Value::Bool(true)) => Strategy::Load,
            _ => Strategy::Local,
        };
        let mcp_servers = match &open.options.mcp_servers {
            Some(servers) => servers.clone(),
            None => {
                let caps = Some(&capabilities).filter(|caps| !caps.is_null());
                let servers = select_mcp_servers(&self.mcp_servers, caps).0;
                if strategy != Strategy::Local {
                    fx.push(Effect::info(
                        "acp.openHistorySession.mcpAttach",
                        format!(
                            "Reopen of session {session_id} attaches {} mcp server(s)",
                            servers.len()
                        ),
                    ));
                }
                servers
            }
        };
        let reports = self
            .book
            .host_reports
            .get(&(session_id.clone(), live.clone()));
        let late_working = reports
            .and_then(|reports| reports.working)
            .filter(|(_, seq)| *seq > open.report_seq)
            .map(|(working, _)| working);
        let late_commands = reports
            .and_then(|reports| reports.background_commands.clone())
            .filter(|(_, seq)| *seq > open.report_seq)
            .map(|(mut list, _)| {
                list["agentId"] = json!(live);
                list
            });
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return self.finish_open(id, None, fx);
        };
        session.agent_id = live.clone();
        if late_working.is_some() {
            session.agent_working = late_working;
        }
        // The owner's list brought its commands.
        if open.owner.is_none() {
            session.background_commands = late_commands;
        }
        session.replaying = Some(match strategy {
            // The host answers for the agent that has the chat, and replays nothing. What comes
            // meanwhile belongs to a new turn, and waits for the end of the open.
            _ if open.owner.is_some() => None,
            Strategy::Load => Some(Replaying::Pending),
            Strategy::Resume => Some(Replaying::Streaming),
            Strategy::Local => None,
        });
        let control = |key: &str| session.rest.get(key).cloned().unwrap_or(Value::Null);
        let baseline = [
            control("modes"),
            control("models"),
            control("configOptions"),
        ];
        let meta = open.payload.get("metadata").cloned().unwrap_or(Value::Null);
        let cwd = js::string_of(meta.get("cwd"));
        let project_id = field(&meta, "projectId").and_then(Value::as_str);
        let additional_directories = self.additional_workspace_roots(&live, &cwd, project_id);
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.capabilities = capabilities;
            open.baseline = Some(baseline);
        }
        let call = |load: bool| {
            let (agent_id, session_id, open) = (live.clone(), session_id.clone(), id);
            let (cwd, additional_directories, mcp_servers) = (
                cwd.clone(),
                additional_directories.clone(),
                mcp_servers.clone(),
            );
            if load {
                Effect::LoadSession {
                    agent_id,
                    session_id,
                    cwd,
                    additional_directories,
                    mcp_servers,
                    open,
                    retried: false,
                }
            } else {
                Effect::ResumeSession {
                    agent_id,
                    session_id,
                    cwd,
                    additional_directories,
                    mcp_servers,
                    open,
                    retried: false,
                }
            }
        };
        match strategy {
            // Its agent has the chat and cannot open it again, nor need to.
            Strategy::Local if open.owner.is_some() && open.of_crew() => {
                self.end_reopen(id, open.keep_error, fx);
                self.finish_open(id, None, fx);
            }
            Strategy::Local => self.finish_open(id, None, fx),
            Strategy::Load => fx.push(call(true)),
            Strategy::Resume => fx.push(call(false)),
        }
    }

    /// A prompt that came in the log while the chat opened has the open turn. `false` when none did.
    fn shows_begun_turn(&mut self, open: &Open) -> bool {
        if let (Some(turn_id), Some(session)) = (&open.begun, self.sessions.get_mut(&open.session_id)) {
            session.open_turn_id = Some(format!("turn:{}", turn_id.as_deref().unwrap_or("live")));
        }
        open.begun.is_some()
    }

    /// `attachLiveTurn`: the host still runs the turn, so the chat takes its
    /// events as they come instead of reopening. `running` is false when only the host's
    /// refusal speaks of a turn.
    fn attach_live_turn(&mut self, id: OpenId, running: bool, fx: &mut Vec<Effect>) {
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        let session_id = open.session_id.clone();
        let payload = &open.payload;
        let messages: Vec<super::types::ChatMessage> = payload
            .get("messages")
            .cloned()
            .and_then(|messages| serde_json::from_value(messages).ok())
            .unwrap_or_default();
        let max_seq = super::history_install::max_payload_seq(payload);
        let last_seq = payload
            .pointer("/metadata/lastSeq")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let watermark = last_seq.max(max_seq);
        let prompt_seq = super::history_install::open_turn_prompt_seq(&messages);
        let cursor = prompt_seq.map_or(watermark, |seq| seq - 1.0);
        if prompt_seq.is_some() {
            self.book
                .live_turn_replay_floors
                .insert(session_id.clone(), cursor);
        }
        let Some(session) = self.sessions.get_mut(&session_id) else {
            let message = format!("no session record to attach for {session_id}");
            return self.finish_open(id, Some(HostError::new(message, None)), fx);
        };
        session.agent_id = open.live_agent.clone();
        session.status = SessionStatus::Active;
        session.last_error = Some(None);
        session.last_error_code = Some(None);
        session.last_error_data = None;
        session.replaying = Some(Some(Replaying::Streaming));
        if running {
            session.active_turn = true;
            session.open_turn_id.get_or_insert_with(|| "turn:live".into());
        }
        fx.push(Effect::info(
            "acp.attachLiveTurn",
            format!(
                "Attaching to live turn for session {session_id} via subscribe/replay instead of resume/load (cursor {cursor}, history watermark {watermark})"
            ),
        ));
        // The app followed a turn that began here while the chat was stopped, so what fails next is
        // that turn, and its Retry sends that prompt.
        if open.options.attach_only {
            self.book.restarts.set_continued(&session_id, false);
        }
        // It runs on its own model, which no heal may change under its turn.
        self.book.reopened.keep(&session_id);
        self.end_reopen(id, false, fx);
        self.finish_open(id, None, fx);
    }

    /// `withSessionActive`, then the replay window ends after the events
    /// already queued.
    fn end_reopen(&mut self, id: OpenId, keep_error: bool, fx: &mut Vec<Effect>) {
        let Some(open) = self.open_of(id) else {
            return;
        };
        let (session_id, generation) = (open.session_id.clone(), open.generation);
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.status = SessionStatus::Active;
            if !keep_error {
                session.last_error = Some(None);
                session.last_error_code = Some(None);
                session.last_error_data = None;
            }
        }
        fx.push(Effect::EndReplay {
            session_id,
            generation,
        });
    }

    /// `session/load` or `session/resume` answered.
    pub(crate) fn on_reopen_done(&mut self, command: &Effect, reply: &Value, fx: &mut Vec<Effect>) {
        let (Effect::LoadSession { open: id, .. } | Effect::ResumeSession { open: id, .. }) =
            command
        else {
            return;
        };
        let Some(open) = self.open_of(*id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            self.clear_replay_if_current(&open);
            return self.finish_open(*id, None, fx);
        }
        if self.follow_continuation(*id, reply, fx) {
            return;
        }
        let session_id = open.session_id.clone();
        if let (Some(baseline), Some(session)) =
            (&open.baseline, self.sessions.get_mut(&session_id))
        {
            // `mergeReopenOutcomeIfUnchanged`: a control an event changed
            // meanwhile keeps its newer value.
            for (key, held) in ["modes", "models", "configOptions"].iter().zip(baseline) {
                let unchanged = session.rest.get(*key).unwrap_or(&Value::Null) == held;
                if let Some(value) = reply.get(*key)
                    && unchanged
                {
                    session.rest.insert((*key).into(), value.clone());
                }
            }
        }
        if matches!(command, Effect::LoadSession { .. })
            && let Some(session) = self.sessions.get_mut(&session_id)
            && session.replaying() == Some(Replaying::Pending)
        {
            // The agent replayed nothing: close the window now, so a later
            // live chunk cannot replace the transcript.
            session.replaying = Some(None);
            super::turn::finalize_streaming(self.messages.get_mut(&session_id));
        }
        self.end_reopen(*id, open.keep_error, fx);
        self.note_kept_mode(&session_id, reply);
        let kept_only = || self.stricter_kept_mode(&session_id).map(|_| Default::default());
        match open.selection.or_else(kept_only) {
            Some(picks) => self.restore_reopened(*id, session_id, picks, fx),
            None => self.finish_open(*id, None, fx),
        }
    }

    /// `session/load` or `session/resume` failed for good.
    pub(crate) fn on_reopen_failed(
        &mut self,
        command: Effect,
        error: HostError,
        fx: &mut Vec<Effect>,
    ) {
        let (Effect::LoadSession { open: id, .. } | Effect::ResumeSession { open: id, .. }) =
            &command
        else {
            return;
        };
        let id = *id;
        let Some(open) = self.open_of(id).cloned() else {
            return;
        };
        if !self.open_current(&open) {
            if matches!(command, Effect::LoadSession { .. }) {
                self.clear_replay_if_current(&open);
            }
            return self.finish_open(id, None, fx);
        }
        if turn_active(&error) {
            self.supersede_restart(&open.session_id);
            return self.attach_live_turn(id, true, fx);
        }
        if let Some(owner) = owner_named(&error)
            && self.agent_status.get(&owner) == Some(&json!("connected"))
        {
            fx.push(Effect::info(
                SOURCE,
                format!("Session {} is owned by live agent {owner}; attaching instead of failing the reopen", open.session_id),
            ));
            if let Some(open) = self.book.history.opens.get_mut(&id) {
                open.live_agent = owner;
            }
            self.supersede_restart(&open.session_id);
            // The host refuses while it still gets the turn ready, too, and that turn can be
            // stopped before the agent has it: only its prompt in the log shows a turn.
            let began = self.shows_begun_turn(&open);
            return self.attach_live_turn(id, (open.turn_live && !open.ended) || began, fx);
        }
        let session_id = open.session_id.clone();
        if owned_by_other(&error) && !open.owner_refused && !open.options.force_new_agent {
            return self.read_refused_reopen_again(id, session_id, fx);
        }
        if super::codex_reopen::is_explained(&error) {
            if matches!(command, Effect::LoadSession { .. }) {
                self.restore_history_transcript(&session_id, &open.payload, open.head_anchored, fx);
            }
            self.fail_open(id, &error, fx);
            return self.note_explained_refusal(&session_id, &error);
        }
        if let Effect::ResumeSession {
            agent_id,
            session_id: _,
            cwd,
            additional_directories,
            mcp_servers,
            ..
        } = command
        {
            let loads = open.capabilities.get("loadSession") == Some(&Value::Bool(true));
            if !(loads && resume_misses_session(&error)) || super::opencode_sessions::lacks_session(&open.capabilities, &error) {
                return self.fail_open(id, &error, fx);
            }
            fx.push(Effect::warn(
                "acp.openHistorySession.resumeFallback",
                format!(
                    "session/resume missed session {session_id}; falling back to session/load once"
                ),
            ));
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.replaying = Some(Some(Replaying::Pending));
            }
            return fx.push(Effect::LoadSession {
                agent_id,
                session_id,
                cwd,
                additional_directories,
                mcp_servers,
                open: id,
                retried: false,
            });
        }
        // A partial replay may have replaced the transcript: put the
        // payload's back.
        self.restore_history_transcript(&session_id, &open.payload, open.head_anchored, fx);
        self.fail_open(id, &error, fx);
    }

    /// Reads the history again, which says whether the turn runs yet, and then asks for the agent
    /// that has the chat. Once per open: a second refusal fails it.
    fn read_refused_reopen_again(&mut self, id: OpenId, session_id: String, fx: &mut Vec<Effect>) {
        if let Some(open) = self.book.history.opens.get_mut(&id) {
            open.owner_refused = true;
            open.owner_asked = false;
            open.owner = None;
        }
        self.supersede_restart(&session_id);
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.replaying = Some(None);
        }
        fx.push(Effect::info(
            SOURCE,
            format!("Another agent works on session {session_id}; looking for it instead of failing the reopen"),
        ));
        fx.push(Effect::ReadSessionPayload {
            session_id,
            read: PayloadRead::HistoryTail(id),
        });
    }

    fn clear_replay_if_current(&mut self, open: &Open) {
        if self.reopen_generation(&open.session_id) != open.generation {
            return;
        }
        if let Some(session) = self.sessions.get_mut(&open.session_id)
            && session.replaying().is_some()
        {
            session.replaying = Some(None);
        }
    }

    /// `scheduleReplayEnd`'s timer ran: the replay window closes, and a title
    /// the replay brought reaches the index.
    pub(crate) fn on_replay_end(&mut self, end: &Effect, fx: &mut Vec<Effect>) {
        let Effect::EndReplay {
            session_id,
            generation,
        } = end
        else {
            return;
        };
        if self.reopen_generation(session_id) != *generation {
            return;
        }
        let Some(session) = self
            .sessions
            .get_mut(session_id)
            .filter(|session| session.replaying().is_some())
        else {
            return;
        };
        session.replaying = Some(None);
        let titled = session
            .title
            .as_deref()
            .is_some_and(|title| !title.is_empty());
        super::turn::finalize_streaming(self.messages.get_mut(session_id));
        let indexed = self
            .session_index
            .iter()
            .any(|entry| entry.get("id").and_then(Value::as_str) == Some(session_id));
        if titled && indexed {
            fx.push(Effect::PersistSession {
                session_id: session_id.clone(),
            });
        }
    }
}
