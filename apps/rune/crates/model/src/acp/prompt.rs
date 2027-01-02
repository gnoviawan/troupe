//! Sending a prompt: the optimistic turn or the queue, the dispatch the app
//! runs through the client's command ledger, and what each outcome does.
//! Port of `runPromptTurn`, `sendPrompt`, `sendPromptBlocks`,
//! `sendQueuedPromptNow`, `cancelPrompt` and the queue actions in
//! `slices/prompt.ts`, and of `prompt-queue-orchestration.ts`.
//!
//! The TypeScript awaits the dispatch inside one async function. Here the
//! send is two steps: [`Effect::DispatchPrompt`] leaves the model, and the app
//! answers with [`Event::PromptSettled`](super::Event) when the command
//! settles. What the second step must remember sits in `Book::dispatches`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::host_error::HostError;
use super::types::{ChatMessage, Object, Role, SessionStatus};
use super::{Effect, Env, State};

/// `COMMAND_RESEND_DELAYS_MS`: the busy-retry ladder; the last delay repeats.
const RETRY_DELAYS_MS: [f64; 4] = [2_000.0, 4_000.0, 8_000.0, 15_000.0];

/// How the agent answered a dispatched prompt command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DispatchOutcome {
    /// A receipt (`accepted`, `in_progress`) or the stop reason the turn ran to.
    Answered(Value),
    /// The host already runs a turn on the session (`ACP_TURN_IN_PROGRESS`).
    Busy,
    /// A definite rejection with the error's message. `agent_dead` when the
    /// agent process went away, whose own crash event reports it.
    /// `code` is the host's own name for the error, when it gave one.
    Failed {
        message: String,
        agent_dead: bool,
        #[serde(default)]
        code: Option<String>,
    },
    /// Nobody knows whether the host took the command: the socket dropped,
    /// timed out or halted before the reply (`isOutcomeUncertainError`).
    /// `outcome_unknown` when the host said so itself: it will not run the
    /// command again, and only the user's check resends it.
    #[serde(rename_all = "camelCase")]
    Uncertain {
        message: String,
        outcome_unknown: bool,
    },
}

/// `String(error)` of the host's busy rejection (`ACP_TURN_IN_PROGRESS`).
pub(crate) const BUSY_ERROR: &str =
    "Error: ACP_TURN_IN_PROGRESS: a prompt turn is already in progress";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSettled {
    pub session_id: String,
    pub turn_id: String,
    pub outcome: DispatchOutcome,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendOptions {
    #[serde(default)]
    pub display_blocks: Option<Vec<Value>>,
    /// Record `display_blocks` on the host as the prompt, so a reload and every other client
    /// show them too and never the wire text.
    #[serde(default)]
    pub record_display: bool,
    /// A launch's first prompt (`leadsQueue`): it goes ahead of what was sent since the chat
    /// opened.
    #[serde(default)]
    pub leads_queue: bool,
}

/// Who started a send, which decides how a failure is reported.
#[derive(Clone, Debug, PartialEq)]
enum Caller {
    /// The composer: a failure rejects the action.
    User,
    /// A launch, for the chat's first prompt: as the composer, but the queue doesn't hold it.
    Launch,
    /// The queue flush after a turn: a failure is logged.
    QueueFlush,
    /// Send-now of a queued item: a failure puts it back at the front.
    SendNow,
    /// An agent switch's handoff prompt: the turn takes over no bubble of its
    /// own, and the outcome moves the switch on.
    Switch(super::switch_run::SwitchId),
    /// A crashed chat's Retry sending its last prompt again (`skipUserAppend`): no second
    /// bubble, and a failure rejects as the user's send does.
    Resend,
}

/// What the outcome of a dispatched prompt needs from when it was sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    caller: Caller,
    /// The agent it went to.
    agent_id: String,
    pub(crate) session_id: String,
    user_blocks: Vec<Value>,
    display_blocks: Option<Vec<Value>>,
    record_display: bool,
    queued_origin: Option<Value>,
    previous_open_turn_id: Option<String>,
    pub(crate) open_turn_id: String,
    user_message_id: String,
    /// The blocks and display blocks as they went on the wire, for a resend.
    wire: (Vec<Value>, Option<Vec<Value>>),
}

impl Dispatch {
    pub(crate) fn wire(&self) -> (Vec<Value>, Option<Vec<Value>>) {
        self.wire.clone()
    }
}

/// A send-now waiting for the running turn to clear.
#[derive(Clone, Debug, PartialEq)]
pub struct SendNow {
    pub item: Value,
}

/// The busy-retry ladder of one session. `armed` names the timer running,
/// so a timer that fires after its retry was dropped does nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BusyRetry {
    attempts: usize,
    armed: Option<u64>,
}

struct Turn {
    caller: Caller,
    blocks: Vec<Value>,
    display: Option<Vec<Value>>,
    record_display: bool,
    queued_origin: Option<Value>,
}

impl State {
    pub(crate) fn send_prompt(
        &mut self,
        session_id: &str,
        blocks: Vec<Value>,
        options: SendOptions,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        if options.leads_queue {
            self.book.awaiting_launch.remove(session_id);
        }
        let turn = Turn {
            caller: if options.leads_queue { Caller::Launch } else { Caller::User },
            blocks,
            display: options.display_blocks,
            record_display: options.record_display,
            queued_origin: None,
        };
        self.run_prompt_turn(session_id, turn, env, fx);
    }

    /// A reopened chat's last user prompt, sent again under its existing bubble
    /// (`retryCrashedSession`): `blocks` on the wire, the bubble's `display` to the host.
    pub(crate) fn resend_last_prompt(
        &mut self,
        session_id: &str,
        blocks: Vec<Value>,
        display: Vec<Value>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let turn = Turn {
            caller: Caller::Resend,
            display: Some(display),
            record_display: true,
            blocks,
            queued_origin: None,
        };
        self.run_prompt_turn(session_id, turn, env, fx);
    }

    /// Put a prompt at the front of the queue.
    pub(super) fn queue_first(&mut self, session_id: &str, blocks: &[Value], display: Option<&Vec<Value>>, env: &mut Env<'_>) {
        // As [`State::resend_last_prompt`]: the host records what the person sees.
        let item = queue_item(blocks, display, true, env);
        self.prompt_queues.entry(session_id.to_owned()).or_default().insert(0, item);
    }

    /// An agent switch's handoff prompt to its new session: the summary and
    /// the draft on the wire, the draft alone as the bubble.
    pub(crate) fn send_handoff_prompt(
        &mut self,
        session_id: &str,
        switch: super::switch_run::SwitchId,
        blocks: Vec<Value>,
        display: Vec<Value>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let turn = Turn {
            caller: Caller::Switch(switch),
            blocks,
            display: Some(display),
            record_display: true,
            queued_origin: None,
        };
        self.run_prompt_turn(session_id, turn, env, fx);
    }

    /// The guard of a read-only GitHub chat: its link's when this client
    /// linked it, else the newest turn that carried it (`readOnlyGuardOf`).
    pub(super) fn read_only_guard(&self, session_id: &str) -> Option<String> {
        if let Some(guard) = self.book.read_only_guards.get(session_id) {
            return Some(guard.clone());
        }
        self.messages
            .get(session_id)?
            .iter()
            .rev()
            .find_map(|message| message.read_only_guard.clone())
    }

    /// `runPromptTurn`, up to the dispatch: queue the prompt behind a busy
    /// session, or open the turn with the user's bubble.
    fn run_prompt_turn(
        &mut self,
        session_id: &str,
        turn: Turn,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let refused = match self.sessions.get(session_id) {
            None => Some(format!("unknown session {session_id}")),
            // A history reopen keeps the record closed until the load lands: a send typed in
            // that window queues and flushes onto the live agent when the open ends.
            Some(session)
                if session.status == SessionStatus::Closed
                    && !self.book.history.opening(session_id) =>
            {
                Some("session is closed".into())
            }
            Some(_) if turn.blocks.is_empty() => Some("prompt content must not be empty".into()),
            Some(_) => None,
        };
        if let Some(message) = refused {
            return match turn.caller {
                Caller::User | Caller::Launch | Caller::Resend => fx.push(Effect::rejected(message)),
                Caller::Switch(id) => self.on_switch_dispatched(id, Some(message), env, fx),
                Caller::QueueFlush | Caller::SendNow => {}
            };
        }
        let session = &self.sessions[session_id];
        let switch = match turn.caller {
            Caller::Switch(id) => Some(id),
            _ => None,
        };
        let turn_id = env.ids.next_id();
        let goal_control = self.is_goal_control(session_id, &turn.blocks);
        let busy = if goal_control { super::opencode_goal::turn_open(session) } else { session.turn_busy() };
        // A mid-reopen session waits too: until the open repoints its agent, a dispatch
        // would reach the old (possibly dead) one.
        let awaiting_agent =
            session.agent_id.is_empty() || self.book.history.opening(session_id);
        let retry_armed = self
            .book
            .busy_retries
            .get(session_id)
            .is_some_and(|retry| retry.armed.is_some());
        let queued_before = self.queued_to_go(session_id) > 0;
        // A Retry's resend is never held here: it goes straight to the host, which
        // puts it at the back of its queue when the turn is busy (as React's does).
        let awaiting_launch = self.book.awaiting_launch.contains(session_id);
        let hold = turn.queued_origin.is_none()
            && !matches!(turn.caller, Caller::Resend | Caller::Launch)
            && ((queued_before && !goal_control) || retry_armed || awaiting_launch);
        // A Retry's resend never queues: its bubble is already on screen, and a
        // queued copy would paint a second one when it flushes (`!skipUserAppend`).
        if (busy || awaiting_agent || hold) && switch.is_none() && turn.caller != Caller::Resend {
            let drain = !busy && !awaiting_agent && !retry_armed;
            let item = match turn.queued_origin {
                Some(origin) => Some((origin, true)),
                None => {
                    let item = queue_item(&turn.blocks, turn.display.as_ref(), turn.record_display, env);
                    Some((item, turn.caller == Caller::Launch || goal_control))
                }
            };
            if let Some((item, front)) = item {
                let queue = self.prompt_queues.entry(session_id.to_owned()).or_default();
                if front {
                    queue.insert(0, item);
                } else {
                    queue.push(item);
                }
            }
            if drain {
                self.flush_next_queued_prompt(session_id, env, fx);
            }
            return;
        }
        let open_turn_id = env.new_id("turn");
        let guard = self.read_only_guard(session_id);
        // A resend takes over the turn its Retry painted, which never ran.
        let previous_open_turn_id = if switch.is_some() || turn.caller == Caller::Resend {
            None
        } else {
            session.open_turn_id.clone()
        };
        let list = self.messages.entry(session_id.to_owned()).or_default();
        // A handoff takes over the trailing draft bubble its caller painted
        // (never a spliced record of the old agent), or shows none for a
        // summary-only handoff.
        let own_user = list.iter().rposition(super::queries::own_prompt);
        // A Retry's resend takes over its own last bubble too, re-stamped to the
        // turn so the host's echo is matched and a busy host takes it off again.
        let takes_over = switch.is_some() || turn.caller == Caller::Resend;
        let user_message_id = match (takes_over, own_user) {
            (true, Some(at)) => {
                let earlier = std::mem::replace(&mut list[at].id, format!("turn:{turn_id}"));
                // The saved history can hold only the earlier attempt (`resentFrom`).
                if earlier.starts_with("turn:") {
                    list[at].rest.insert("resentFrom".to_owned(), json!(earlier));
                }
                if guard.is_some() {
                    list[at].read_only_guard.clone_from(&guard);
                }
                list[at].id.clone()
            }
            (true, None) if turn.caller == Caller::Resend => String::new(),
            (true, None) if turn.display.as_ref().is_some_and(Vec::is_empty) => String::new(),
            _ => {
                let message = ChatMessage {
                    id: format!("turn:{turn_id}"),
                    role: Role::User,
                    blocks: turn.display.clone().unwrap_or_else(|| turn.blocks.clone()),
                    streaming: false,
                    timestamp: env.now,
                    seq: Some(self.book.next_seq()),
                    host_seq: None,
                    message_id: None,
                    read_only_guard: guard,
                    rest: Object::from_iter([("sentHere".to_owned(), json!(true))]),
                };
                let id = message.id.clone();
                self.messages
                    .entry(session_id.to_owned())
                    .or_default()
                    .push(message);
                id
            }
        };
        let session = self.sessions.get_mut(session_id).expect("checked above");
        session.active_turn = true;
        session.open_turn_id = Some(open_turn_id.clone());
        session
            .rest
            .insert("latestPromptTurnId".into(), json!(turn_id));
        session.last_error = Some(None);
        session.last_error_code = Some(None);
        session.last_error_data = None;
        let agent_id = session.agent_id.clone();
        self.book
            .active_wire_turns
            .insert(session_id.to_owned(), turn_id.clone());
        self.book.restarts.set_continued(session_id, false);
        fx.push(Effect::PersistSession {
            session_id: session_id.to_owned(),
        });
        let (blocks, display_blocks) = match self.read_only_guard(session_id) {
            Some(guard) => {
                let guard = json!({ "type": "text", "text": guard });
                let with_guard = |blocks: &[Value]| [std::slice::from_ref(&guard), blocks].concat();
                (
                    with_guard(&turn.blocks),
                    turn.display.as_deref().map(with_guard),
                )
            }
            None => (
                turn.blocks.clone(),
                // A summary-only handoff has no display blocks to pass to the host.
                turn.display.clone().filter(|display| turn.record_display && !display.is_empty()),
            ),
        };
        // The host records this override as the prompt, and every reader reads a recorded prompt
        // as wire text: encode it so that reading restores exactly what the user typed.
        let display_blocks = display_blocks.map(super::wire_display::display_record_blocks);
        if switch.is_some() && turn.display.as_ref().is_some_and(Vec::is_empty) {
            self.book.handoff_only_turns.insert(turn_id.clone());
        }
        let wire = (blocks.clone(), display_blocks.clone());
        let sent_to = agent_id.clone();
        fx.push(Effect::DispatchPrompt {
            agent_id,
            session_id: session_id.to_owned(),
            turn_id: turn_id.clone(),
            blocks,
            display_blocks,
        });
        self.book.dispatches.insert(
            turn_id,
            Dispatch {
                caller: turn.caller,
                agent_id: sent_to,
                session_id: session_id.to_owned(),
                user_blocks: turn.blocks,
                display_blocks: turn.display,
                record_display: turn.record_display,
                queued_origin: turn.queued_origin,
                previous_open_turn_id,
                open_turn_id,
                user_message_id,
                wire,
            },
        );
    }

    /// The dispatched prompt command settled.
    pub(crate) fn on_prompt_settled(
        &mut self,
        settled: PromptSettled,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        if self.book.reconcile.resending(&settled.turn_id) {
            return self.on_resend_settled(&settled.turn_id, settled.outcome, fx);
        }
        let Some(dispatch) = self.book.dispatches.remove(&settled.turn_id) else {
            return;
        };
        let session_id = dispatch.session_id.clone();
        let caller = dispatch.caller.clone();
        if let DispatchOutcome::Failed { code: Some(code), .. } = &settled.outcome
            && code == super::restart::lost_session::LOST_CODE
            // A resend that fails so too is reported: one recovery per prompt.
            && matches!(caller, Caller::User | Caller::Launch | Caller::QueueFlush | Caller::SendNow)
            && self.recover_lost_session(&session_id, &dispatch.agent_id, &dispatch.user_message_id, dispatch.user_blocks.clone(), env, fx)
        {
            self.reset_busy_retry(&session_id);
            return;
        }
        let switch = match caller {
            Caller::Switch(id) => Some(id),
            _ => None,
        };
        let mut failure = None;
        let sent = matches!(settled.outcome, DispatchOutcome::Answered(_) | DispatchOutcome::Uncertain { .. });
        match settled.outcome {
            DispatchOutcome::Answered(result) => {
                log_receipt(&settled.turn_id, &session_id, &result, fx);
                self.reset_busy_retry(&session_id);
            }
            DispatchOutcome::Uncertain {
                outcome_unknown, ..
            } => {
                self.reset_busy_retry(&session_id);
                self.on_prompt_uncertain(settled.turn_id, dispatch, outcome_unknown, fx);
            }
            DispatchOutcome::Busy => {
                self.book.active_wire_turns.remove(&session_id);
                self.book.reconcile.echoed.remove(&session_id);
                if dispatch.user_message_id.is_empty() {
                    // The summary-only handoff recovers a bubble of its own.
                    self.book.next_seq();
                }
                self.recover_to_queue(&dispatch, env);
                if !self
                    .sessions
                    .get(&session_id)
                    .is_some_and(|s| s.turn_busy())
                {
                    self.schedule_busy_retry(&session_id, fx);
                }
            }
            DispatchOutcome::Failed {
                message,
                agent_dead,
                code,
            } => {
                let raw = message.clone();
                let judged = (!agent_dead && switch.is_none())
                    .then(|| self.opencode_reply_failed(&session_id, &dispatch.agent_id, &settled.turn_id, &dispatch.open_turn_id, &raw, code.as_deref()))
                    .flatten();
                if !agent_dead && judged.is_none() {
                    self.note_refused_prompt(&dispatch.agent_id, &session_id, &settled.turn_id, &raw, code.as_deref());
                }
                let expired = !agent_dead && judged.is_none() && super::auth_retry::is_auth_retriable(&HostError::new(raw.clone(), code));
                // `String(error)`, as the store keeps and shows it.
                let message = judged.as_ref().map_or_else(|| format!("Error: {message}"), |judged| judged.message.clone());
                self.reset_busy_retry(&session_id);
                if !judged.as_ref().is_some_and(|judged| judged.late) {
                    self.fail_prompt_turn(&session_id, message.clone(), agent_dead);
                }
                let mut rejection = None;
                match dispatch.caller {
                    Caller::Switch(_) => failure = Some(raw),
                    Caller::User | Caller::Launch | Caller::Resend => rejection = Some(Effect::ActionRejected { message, request: None }),
                    Caller::SendNow => {
                        self.book.reconcile.send_now_refused.insert(session_id.clone());
                        if let Some(origin) = dispatch.queued_origin.clone() {
                            self.prompt_queues
                                .entry(session_id.clone())
                                .or_default()
                                .insert(0, origin);
                        }
                        rejection = Some(Effect::ActionRejected { message, request: None });
                    }
                    Caller::QueueFlush if !agent_dead => {
                        fx.push(Effect::warn(
                            "acp-store.flushNextQueuedPrompt",
                            format!(
                                "Queued prompt on session {session_id} failed to send: {message}"
                            ),
                        ));
                        rejection = Some(Effect::Toast {
                            level: "error".into(),
                            message: format!("Failed to send queued message: {message}"),
                            detail: None,
                        });
                    }
                    Caller::QueueFlush => {}
                }
                if judged.is_some_and(|judged| judged.quiet) {
                    rejection = None;
                }
                if expired {
                    self.reauthenticate_for_prompt(&dispatch.agent_id, &session_id, &settled.turn_id, rejection, fx);
                } else {
                    fx.extend(rejection);
                }
            }
        }
        // A steer still out holds the queue too: its reply lets it go (`steers_back`).
        if caller == Caller::SendNow && !self.book.steers.contains_key(&session_id) {
            self.suppress_queue_flush.remove(&session_id);
            if sent && !self.book.reconcile.send_now_refused.contains(&session_id) {
                // Its turn can have ended before this reply, and that flush was held back.
                self.flush_next_queued_prompt(&session_id, env, fx);
            }
        }
        if let Some(id) = switch {
            self.on_switch_dispatched(id, failure, env, fx);
        }
    }

    /// `failTurn`: a definite rejection ends the turn and shows its error,
    /// unless the agent went away, whose crash event reports it.
    pub(crate) fn fail_prompt_turn(&mut self, session_id: &str, message: String, agent_dead: bool) {
        if let Some(turn_id) = self.book.active_wire_turns.get(session_id) {
            self.book.reconcile.refused.insert(turn_id.clone());
        }
        self.forget_prompt_turn(session_id);
        super::turn::finalize_streaming(self.messages.get_mut(session_id));
        let other = self.other_open_turn(session_id).filter(|_| !agent_dead);
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.active_turn = other.is_some();
            session.open_turn_id = other;
            if !agent_dead {
                session.last_error = Some(Some(message));
            }
        }
    }

    /// `recoverPromptToQueue`: the host was busy, so the bubble comes off and
    /// the prompt waits at the end of the queue (a dequeued item at the front).
    fn recover_to_queue(&mut self, dispatch: &Dispatch, env: &mut Env<'_>) {
        let session_id = dispatch.session_id.as_str();
        let restored = self.sessions.get(session_id).map(|session| {
            if session.open_turn_id.as_deref() == Some(dispatch.open_turn_id.as_str()) {
                dispatch.previous_open_turn_id.clone().or_else(|| self.other_open_turn(session_id))
            } else {
                session.open_turn_id.clone()
            }
        });
        let item = match &dispatch.queued_origin {
            Some(origin) => origin.clone(),
            None => queue_item(
                &dispatch.user_blocks,
                dispatch.display_blocks.as_ref(),
                // Only a send that asked for it: a handoff's item stays as React writes it.
                dispatch.record_display && matches!(dispatch.caller, Caller::User | Caller::Launch),
                env,
            ),
        };
        // What waits in the queue was sent after it.
        self.prompt_queues.entry(session_id.to_owned()).or_default().insert(0, item);
        self.messages
            .entry(session_id.to_owned())
            .or_default()
            .retain(|message| message.id != dispatch.user_message_id);
        if let (Some(session), Some(restored)) = (self.sessions.get_mut(session_id), restored) {
            session.active_turn = restored.is_some();
            session.open_turn_id = restored;
            session.last_error = Some(None);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
    }

    /// `scheduleBusyQueueRetry`: the host called the session busy while no
    /// turn runs here, so another client holds its gate; retry the queue.
    fn schedule_busy_retry(&mut self, session_id: &str, fx: &mut Vec<Effect>) {
        self.book.retry_generation += 1;
        let generation = self.book.retry_generation;
        let retry = self
            .book
            .busy_retries
            .entry(session_id.to_owned())
            .or_default();
        if retry.armed.is_some() {
            return;
        }
        let delay_ms = RETRY_DELAYS_MS[retry.attempts.min(RETRY_DELAYS_MS.len() - 1)];
        retry.attempts += 1;
        retry.armed = Some(generation);
        fx.push(Effect::RetryQueueAfter {
            session_id: session_id.to_owned(),
            delay_ms,
            generation,
        });
        fx.push(Effect::info(
            "acp-store.busyQueueRetry",
            format!(
                "Prompt on session {session_id} was rejected as busy with no turn running here; retrying the queue in {delay_ms}ms (attempt {})",
                retry.attempts
            ),
        ));
    }

    /// The busy-retry timer `generation` ran out.
    pub(crate) fn on_queue_retry_due(
        &mut self,
        session_id: &str,
        generation: u64,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(retry) = self.book.busy_retries.get_mut(session_id) else {
            return;
        };
        if retry.armed != Some(generation) {
            return;
        }
        retry.armed = None;
        if !self.sessions.contains_key(session_id) {
            self.book.busy_retries.remove(session_id);
            return;
        }
        self.flush_next_queued_prompt(session_id, env, fx);
    }

    /// `resetBusyQueueRetry`: an armed retry belongs to a later prompt.
    fn reset_busy_retry(&mut self, session_id: &str) {
        if !self
            .book
            .busy_retries
            .get(session_id)
            .is_some_and(|retry| retry.armed.is_some())
        {
            self.book.busy_retries.remove(session_id);
        }
    }

    /// `clearBusyQueueRetry`: a timer still running finds no retry and stops.
    pub(crate) fn clear_busy_retry(&mut self, session_id: &str) {
        self.book.busy_retries.remove(session_id);
    }

    /// `flushNextQueuedPrompt`: send the next queued prompt once the chat is
    /// idle.
    pub(crate) fn flush_next_queued_prompt(
        &mut self,
        session_id: &str,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        if self.suppress_queue_flush.contains_key(session_id) || self.book.awaiting_launch.contains(session_id) {
            return;
        }
        let Some(session) = self.sessions.get(session_id) else {
            return;
        };
        if session.status == SessionStatus::Closed || session.turn_busy() {
            return;
        }
        if self.hold_unanswered_steers(session_id, fx) {
            return;
        }
        // A steer whose reply was uncertain and that never landed goes first.
        if let Some(parked) = self.book.parked_steers.remove(session_id) {
            let queue = self.prompt_queues.entry(session_id.to_owned()).or_default();
            queue.splice(0..0, parked);
        }
        let next = self.prompt_queues.get_mut(session_id).and_then(|queue| {
            let at = queue.iter().position(|item| !waits_for_person(item))?;
            Some(queue.remove(at))
        });
        let Some(next) = next else {
            self.clear_busy_retry(session_id);
            return;
        };
        let turn = Turn {
            caller: Caller::QueueFlush,
            blocks: item_blocks(&next, "blocks"),
            display: next.get("displayBlocks").and_then(Value::as_array).cloned(),
            record_display: next.get(RECORD_DISPLAY) == Some(&json!(true)),
            queued_origin: Some(next),
        };
        self.run_prompt_turn(session_id, turn, env, fx);
    }

    /// What waits in this chat was meant for another talk. It stays in the queue, where the person
    /// sees it, and goes out only when they say so.
    pub fn leave_queue_to_person(&mut self, session_id: &str) {
        for item in self.prompt_queues.get_mut(session_id).into_iter().flatten() {
            item[LEFT_TO_PERSON] = json!(true);
        }
    }

    /// How many queued prompts go out by themselves.
    pub fn queued_to_go(&self, session_id: &str) -> usize {
        self.prompt_queues.get(session_id).into_iter().flatten().filter(|item| !waits_for_person(item)).count()
    }

    /// `queuedFileUris`: the files that the prompts still waiting in a session link to: held
    /// steers, then its queue.
    pub fn queued_file_uris(&self, session_id: &str) -> Vec<String> {
        let held = self.book.parked_steers.get(session_id);
        let queue = self.prompt_queues.get(session_id);
        // And those of a prompt that may go again once its lost session is back.
        let sent = self.book.dispatches.values().filter(|d| d.session_id == session_id).map(|d| d.user_blocks.as_slice());
        let again = self.blocks_to_recover(session_id, sent);
        held.into_iter()
            .chain(queue)
            .flatten()
            .flat_map(|item| item_blocks(item, "blocks"))
            .chain(again)
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("resource_link"))
            .filter_map(|block| block.get("uri").and_then(Value::as_str).map(str::to_owned))
            .collect()
    }

    pub(crate) fn remove_queued_prompt(&mut self, session_id: &str, queue_id: &Value) {
        let queue = self.prompt_queues.entry(session_id.to_owned()).or_default();
        queue.retain(|item| item.get("id") != Some(queue_id));
        if queue.is_empty() {
            self.clear_busy_retry(session_id);
        }
    }

    /// `reorderQueuedPrompt`: move one item to `to_index`, clamped.
    pub(crate) fn move_queued_prompt(
        &mut self,
        session_id: &str,
        queue_id: &Value,
        to_index: f64,
        fx: &mut Vec<Effect>,
    ) {
        let Some(queue) = self.prompt_queues.get_mut(session_id) else {
            return;
        };
        let Some(from) = queue
            .iter()
            .position(|item| item.get("id") == Some(queue_id))
        else {
            return;
        };
        let to = to_index.max(0.0).min((queue.len() - 1) as f64) as usize;
        if to == from {
            return;
        }
        let item = queue.remove(from);
        queue.insert(to, item);
        fx.push(Effect::info(
            "acp-store:prompt-queue",
            format!(
                "Chat {session_id} moved a queued prompt to place {}",
                crate::js_number(to_index + 1.0)
            ),
        ));
    }

    pub(crate) fn clear_queued_prompts(&mut self, session_id: &str, fx: &mut Vec<Effect>) {
        let count = self.prompt_queues.get(session_id).map_or(0, Vec::len);
        if count == 0 {
            return;
        }
        self.prompt_queues.insert(session_id.to_owned(), Vec::new());
        self.clear_busy_retry(session_id);
        fx.push(Effect::info(
            "acp-store:prompt-queue",
            format!(
                "Chat {session_id} cleared {count} queued prompt{}",
                if count == 1 { "" } else { "s" }
            ),
        ));
    }

    /// `sendQueuedPromptNow`: send one queued item ahead of the queue,
    /// stopping the running turn first.
    pub(crate) fn send_queued_prompt_now(
        &mut self,
        session_id: &str,
        queue_id: &Value,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let queue = self.prompt_queues.get_mut(session_id).into_iter().flatten();
        let item = queue.filter_map(Value::as_object_mut).find(|item| item.get("id") == Some(queue_id)).map(|item| {
            item.remove(LEFT_TO_PERSON);
            Value::Object(item.clone())
        });
        let Some(item) = item else {
            return fx.push(Effect::rejected("queued prompt not found"));
        };
        let Some(session) = self.sessions.get(session_id) else {
            return fx.push(Effect::rejected(format!("unknown session {session_id}")));
        };
        if session.status == SessionStatus::Closed {
            // A reopen in flight (a stopped chat's automatic resume) flushes the item: it
            // waits at the head.
            if self.book.history.opening(session_id) {
                self.move_queued_prompt(session_id, queue_id, 0.0, fx);
                return;
            }
            return fx.push(Effect::rejected("session is closed"));
        }
        if self.book.awaiting_launch.contains(session_id) {
            // The launch's first prompt goes before it, and then it is next.
            self.move_queued_prompt(session_id, queue_id, 0.0, fx);
            return;
        }
        let busy = session.turn_busy();
        let agent_id = session.agent_id.clone();
        let steers = busy && self.session_can_steer(session_id);
        if let Some(queue) = self.prompt_queues.get_mut(session_id) {
            queue.retain(|queued| queued.get("id") != Some(queue_id));
        }
        self.suppress_queue_flush
            .insert(session_id.to_owned(), json!(true));
        self.book.reconcile.send_now_refused.remove(session_id);
        if steers {
            // The agent takes it into the running turn; the host's
            // `user_steer` draws the bubble.
            self.steer_queued_prompt(session_id, agent_id, item, fx);
            return;
        }
        if busy {
            fx.push(Effect::CancelPrompt {
                agent_id,
                session_id: session_id.to_owned(),
                turn_id: self.turn_to_stop(session_id),
            });
            self.hold_send_now(session_id, item);
            return;
        }
        self.send_now(session_id, item, env, fx);
    }

    fn send_now(&mut self, session_id: &str, item: Value, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        let turn = Turn {
            caller: Caller::SendNow,
            blocks: item_blocks(&item, "blocks"),
            display: item.get("displayBlocks").and_then(Value::as_array).cloned(),
            record_display: true,
            queued_origin: Some(item),
        };
        let dispatches = self.book.dispatches.len();
        self.run_prompt_turn(session_id, turn, env, fx);
        if self.book.dispatches.len() == dispatches {
            // Queued again behind something else: nothing waits on an answer.
            self.suppress_queue_flush.remove(session_id);
        }
    }

    /// `item` goes out once the running turn has cleared. Behind another one that waits for
    /// that, it goes first in the queue, flushed at the turn end.
    pub(super) fn hold_send_now(&mut self, session_id: &str, item: Value) {
        if self.book.send_now.contains_key(session_id) {
            self.prompt_queues.entry(session_id.to_owned()).or_default().insert(0, item);
        } else {
            self.book.send_now.insert(session_id.to_owned(), SendNow { item });
        }
    }

    /// A send-now waiting on the turn it stopped goes out once that turn
    /// has cleared.
    pub(crate) fn resume_send_now(
        &mut self,
        session_id: &str,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        if self
            .sessions
            .get(session_id)
            .is_some_and(|session| session.turn_busy())
        {
            return;
        }
        // A steer still out may yet stop this turn or land: its reply sends this.
        if self.book.steers.contains_key(session_id) {
            return;
        }
        if let Some(pending) = self.book.send_now.remove(session_id) {
            self.send_now(session_id, pending.item, env, fx);
        }
    }

    /// `cancelPrompt`: stop the turn, or the agent's own work outside one.
    /// A prompt still waiting to be confirmed is abandoned, and its turn
    /// ends here: a host that never saw it sends no terminator.
    pub(crate) fn cancel_prompt(&mut self, session_id: &str, env: &Env<'_>, fx: &mut Vec<Effect>) {
        let Some(session) = self.sessions.get(session_id) else {
            return;
        };
        let agent_id = session.agent_id.clone();
        let cancel = |turn_id| Effect::CancelPrompt {
            agent_id: agent_id.clone(),
            session_id: session_id.to_owned(),
            turn_id,
        };
        if !session.active_turn {
            if session.agent_working == Some(true) {
                fx.push(cancel(None));
            }
            return;
        }
        let open_turn_id = session.open_turn_id.clone();
        let cancel = cancel(self.press_stop(session_id, env.now, fx));
        let abandoned = self.abandon_pending_prompt(session_id, &agent_id);
        fx.push(cancel);
        if abandoned {
            fx.push(Effect::EndTurn(super::turn::TurnEnd {
                session_id: session_id.to_owned(),
                stop_reason: Some("cancelled".into()),
                turn_id: open_turn_id,
            }));
        }
    }
}

/// `settleDispatch`'s log: the host answered the prompt command.
pub(crate) fn log_receipt(turn_id: &str, session_id: &str, result: &Value, fx: &mut Vec<Effect>) {
    let answer = match result.get("receipt").and_then(Value::as_str) {
        Some(receipt @ ("accepted" | "in_progress")) => format!("with a {receipt} receipt"),
        _ => format!("with stop reason {}", super::js::string_of(Some(result))),
    };
    fx.push(Effect::info(
        "acp-store.promptReceipt",
        format!(
            "Prompt turn {turn_id} on session {session_id} answered {answer}; awaiting its prompt_complete"
        ),
    ));
}

fn item_blocks(item: &Value, key: &str) -> Vec<Value> {
    item.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// A queued item's mark that the host records its display blocks ([`SendOptions::record_display`]).
pub const RECORD_DISPLAY: &str = "recordDisplay";

/// A queued item's mark that only the person sends it ([`State::leave_queue_to_person`]).
const LEFT_TO_PERSON: &str = "leftToPerson";

pub fn waits_for_person(item: &Value) -> bool {
    item.get(LEFT_TO_PERSON) == Some(&json!(true))
}

/// `appendQueuedPrompt`'s item.
fn queue_item(
    blocks: &[Value],
    display: Option<&Vec<Value>>,
    record_display: bool,
    env: &mut Env<'_>,
) -> Value {
    let mut item = json!({ "id": env.new_id("queue"), "blocks": blocks, "createdAt": env.now });
    if let Some(display) = display {
        item["displayBlocks"] = json!(display);
        if record_display {
            item[RECORD_DISPLAY] = json!(true);
        }
    }
    item
}
