//! The end of a prompt turn and the agent's work outside one: the host's
//! `prompt_complete`, the deferred close it schedules, `agent_working` and
//! `background_commands`. Port of those handlers in `slices/prompt.ts`, of
//! the turn-end helpers in `helpers.ts`, and of `host-session-reports.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::transcript::{split_read_only_guard, strip_handoff_preamble};
use super::types::{ChatMessage, PlanEntry, Role};
use super::wire_display::{SkillPaths, wire_blocks_to_display_with_skills};
use super::{Effect, Env, State, js};
use crate::crew_circles::Circles;
use crate::notify::chat::is_failure;

/// `ENDED_PROMPT_TURN_LIMIT`.
const ENDED_PROMPT_TURNS: usize = 256;
const SWITCH_SPLICE_ID_PREFIX: &str = "switch-splice:";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCompleteEvent {
    pub agent_id: String,
    pub session_id: String,
    pub stop_reason: String,
    #[serde(default)]
    pub turn_id: Option<String>,
    /// What went wrong, when something did.
    #[serde(default)]
    pub error: Option<Value>,
}

/// What is known of the turns of a chat that failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Failed {
    /// How many left no turn-end notice: their error came first and closed them.
    unnoted: u64,
    /// Whether the last turn failed.
    is_last: bool,
    /// Whether that was because of the limit of its AI.
    pub at_limit: bool,
    /// The host stopped it, because its teammate did the same step again and again.
    pub in_circles: Option<Circles>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentWorkingEvent {
    pub agent_id: String,
    pub session_id: String,
    pub working: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundCommandsEvent {
    pub agent_id: String,
    pub session_id: String,
    pub revision: f64,
    pub commands: Value,
}

/// The close a `prompt_complete` schedules once the events already queued
/// have landed, so chunks racing the terminator still join the turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnEnd {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// The turn to close; `None` closes an `activeTurn`-only session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

/// The newest `agent_working` and `background_commands` report of one agent
/// in one session, each with the report counter when it arrived.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostReports {
    pub working: Option<(bool, u64)>,
    pub background_commands: Option<(Value, u64)>,
}

/// `noteForStopReason`: the line a stop reason other than a normal end shows.
pub(crate) fn note_for_stop_reason(reason: &str) -> Option<String> {
    Some(match reason {
        "refusal" => "The agent refused to continue.".into(),
        "max_tokens" => "Response stopped: token limit reached.".into(),
        "max_turn_requests" => "Response stopped: too many tool-call rounds.".into(),
        "end_turn" | "cancelled" => return None,
        "interrupted" => "Interrupted by server restart.".into(),
        "error" => "The turn ended with an error.".into(),
        "timeout" => "The turn timed out.".into(),
        "crashed" => "The agent stopped unexpectedly.".into(),
        other => format!("Response stopped: {other}"),
    })
}

/// `settleRunningPlan`: nothing runs once the turn is over.
pub(crate) fn settle_running_plan(entries: &[PlanEntry]) -> Option<Vec<PlanEntry>> {
    let running = |entry: &PlanEntry| entry.text("status") == Some("in_progress");
    if !entries.iter().any(running) {
        return None;
    }
    Some(
        entries
            .iter()
            .map(|entry| {
                let mut entry = entry.clone();
                if running(&entry) {
                    entry.0.insert("status".into(), json!("pending"));
                }
                entry
            })
            .collect(),
    )
}

/// `isTermulPlanFenceBlock`: the whole text is one `termul-plan` fence.
fn is_plan_fence(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("```termul-plan") else {
        return false;
    };
    rest.strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))
        .is_some_and(|rest| rest.ends_with("\n```"))
}

/// `appendPlanSnapshot`: put the plan, as a `termul-plan` fence, on the
/// turn's last agent message, so a reopened chat restores the panel.
fn append_plan_snapshot(messages: &mut [ChatMessage], plan: &[PlanEntry]) {
    if plan.is_empty() {
        return;
    }
    let Some(target) = messages.iter_mut().rev().find(|message| {
        message.role == Role::Agent && !message.id.starts_with(SWITCH_SPLICE_ID_PREFIX)
    }) else {
        return;
    };
    let is_text = |block: &Value| block.get("type").and_then(Value::as_str) == Some("text");
    let text_of = |block: &Value| {
        block
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    target
        .blocks
        .retain(|block| !is_text(block) || !is_plan_fence(&text_of(block)));
    if let Some(last) = target
        .blocks
        .iter_mut()
        .rev()
        .find(|block| is_text(block) && !text_of(block).is_empty())
    {
        let text = text_of(last);
        if !text.ends_with('\n') {
            last["text"] = json!(format!("{text}\n"));
        }
    }
    let plan = serde_json::to_string(plan).expect("a plan serializes");
    target
        .blocks
        .push(json!({ "type": "text", "text": format!("```termul-plan\n{plan}\n```") }));
}

/// `normalizeUserMessageBlocks`: the read-only guard and a handoff preamble come off, and the
/// wire framing of the prompt (skill paths, file markers, chat envelopes) reads as the chips
/// the sender's bubble showed. What was typed on a phone has none of them.
pub(crate) fn normalize_user_message(message: &mut ChatMessage) {
    if message.role != Role::User || crate::crew_via::is_elsewhere(message) {
        return;
    }
    let (guard, blocks) = split_read_only_guard(std::mem::take(&mut message.blocks));
    message.blocks = blocks;
    if guard.is_some() {
        message.read_only_guard = guard;
    }
    let boundary = message.rest.get("handoffBoundary") == Some(&Value::Bool(true));
    let first = message
        .blocks
        .first()
        .filter(|first| first.get("type").and_then(Value::as_str) == Some("text"))
        .and_then(|first| first.get("text"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(first) = first {
        match strip_handoff_preamble(&first) {
            None if message.blocks.len() == 1 && boundary => return,
            None => {
                message.blocks.remove(0);
                let boundary = message.blocks.is_empty();
                message
                    .rest
                    .insert("handoffBoundary".into(), json!(boundary));
            }
            Some(stripped) if stripped != first => {
                message.blocks[0]["text"] = json!(stripped);
                message
                    .rest
                    .insert("handoffBoundary".into(), json!(boundary));
            }
            Some(_) => {}
        }
    }
    let (blocks, skills) = wire_blocks_to_display_with_skills(std::mem::take(&mut message.blocks));
    message.blocks = blocks;
    keep_wire_skills(&mut message.rest, skills);
}

/// The skills a restored prompt's framing named. Its skill chips carry no path, and a Retry
/// frames the wire with them again (see `queries::wire_skills`).
pub(crate) fn keep_wire_skills(rest: &mut super::types::Object, skills: SkillPaths) {
    if !skills.is_empty() {
        let skills = skills
            .into_iter()
            .map(|(name, path)| json!({ "name": name, "path": path }));
        rest.insert(
            super::queries::WIRE_SKILLS_KEY.into(),
            Value::Array(skills.collect()),
        );
    }
}

/// A Retry's new bubble keeps the skill paths the retried prompt was framed with, so a later
/// Retry of that bubble frames them again.
pub fn carry_wire_skills(message: &mut ChatMessage, skills: Vec<(String, String)>) {
    if !message.rest.contains_key(super::queries::WIRE_SKILLS_KEY) {
        keep_wire_skills(&mut message.rest, skills);
    }
}

/// `finalizeStreaming`: every streaming message of the session stops.
pub(crate) fn finalize_streaming(messages: Option<&mut Vec<ChatMessage>>) {
    for message in messages.into_iter().flatten().filter(|m| m.streaming) {
        message.streaming = false;
        normalize_user_message(message);
    }
}

/// Whether the host began this turn to go on with the one before it, as its AI had reached a limit or
/// a sub-agent of it reported.
fn goes_on(turn_id: &str) -> bool {
    ["claude-limit-", "codex-limit-", "antigravity-limit-", "subagent-wake-"].iter().any(|start| turn_id.starts_with(start))
}

impl State {
    /// `claimPromptTurnEnd`: true the first time a turn id ends.
    pub(crate) fn claim_turn_end(&mut self, turn_id: &str) -> bool {
        let ended = &mut self.book.ended_prompt_turns;
        if ended.iter().any(|id| id == turn_id) {
            return false;
        }
        ended.push_back(turn_id.to_owned());
        if ended.len() > ENDED_PROMPT_TURNS {
            ended.pop_front();
        }
        true
    }

    /// The host's id of the last turn of a chat that this client heard the end of. One with which the
    /// host goes on with an answer counts to the turn that the answer began in.
    #[must_use]
    pub fn ended_turn(&self, session_id: &str) -> Option<&str> {
        self.book.last_ended_turns.get(session_id).map(String::as_str)
    }

    /// The host's id of the turn that runs in a chat, whoever began it. See [`State::ended_turn`].
    #[must_use]
    pub fn running_turn(&self, session_id: &str) -> Option<&str> {
        let own = self.book.active_wire_turns.get(session_id);
        let turn = own.or_else(|| self.book.reconcile.others.get(session_id)).map(String::as_str);
        if turn.is_some_and(goes_on) { self.ended_turn(session_id) } else { turn }
    }

    /// `lastErrorAfterStop`: a failed turn keeps the specific error an
    /// `agent_error` recorded; other stops show their note.
    fn last_error_after_stop(&mut self, session_id: &str, reason: &str) {
        let Some(session) = self.sessions.get_mut(session_id) else {
            return;
        };
        let note = note_for_stop_reason(reason);
        let failed = matches!(reason, "error" | "timeout" | "crashed");
        let keep = if failed {
            session.last_error != Some(None)
        } else {
            note.is_none()
        };
        if !keep {
            session.last_error = Some(note);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
    }

    pub(crate) fn indexed(&self, session_id: &str) -> bool {
        self.sessions.contains_key(session_id)
            && self
                .session_index
                .iter()
                .any(|entry| entry.get("id").and_then(Value::as_str) == Some(session_id))
    }

    pub(crate) fn on_prompt_complete(
        &mut self,
        event: PromptCompleteEvent,
        event_seq: Option<f64>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let session_id = event.session_id.as_str();
        if self.book.history_covered(session_id, event_seq) {
            return;
        }
        self.book.history.turn_ended(session_id);
        if let Some(turn_id) = event.turn_id.as_deref().filter(|id| !id.is_empty()) {
            if self.book.reconcile.others.get(session_id).is_some_and(|other| other == turn_id) {
                self.book.reconcile.others.remove(session_id);
            }
            // A terminator for another turn than the one this client opened
            // is a stale replay of an earlier turn.
            if self
                .book
                .active_wire_turns
                .get(session_id)
                .is_some_and(|open| open != turn_id)
            {
                return;
            }
            if !self.claim_turn_end(turn_id) {
                self.flush_next_queued_prompt(session_id, env, fx);
                return;
            }
            if !goes_on(turn_id) {
                self.book.last_ended_turns.insert(session_id.to_owned(), turn_id.to_owned());
            }
        }
        if self.settle_collector(session_id, Ok(event.stop_reason.clone())) {
            return;
        }
        self.note_failure(&event);
        let live_plan = self.plans.get(session_id);
        let settled = live_plan.and_then(|plan| settle_running_plan(plan));
        if let (Some(live), Some(settled)) = (live_plan, settled) {
            let stopped = live
                .iter()
                .filter(|entry| entry.text("status") == Some("in_progress"))
                .count();
            fx.push(Effect::info(
                "planSession",
                format!(
                    "Turn ended ({}) for session {session_id}; {stopped} in-progress plan item(s) returned to pending",
                    event.stop_reason
                ),
            ));
            self.plans.insert(session_id.to_owned(), settled);
        }
        let plan = self.plans.get(session_id).cloned().unwrap_or_default();
        if let Some(messages) = self.messages.get_mut(session_id) {
            append_plan_snapshot(messages, &plan);
        }
        finalize_streaming(self.messages.get_mut(session_id));
        let raised_here = |prompt_session: &str, prompt_agent: &str| {
            prompt_session == session_id && prompt_agent == event.agent_id
        };
        self.pending_permissions
            .retain(|_, p| !raised_here(&p.session_id, &p.agent_id));
        self.pending_questions
            .retain(|_, q| !raised_here(&q.session_id, &q.agent_id));
        self.pending_elicitations
            .retain(|_, e| !raised_here(&e.session_id, &e.agent_id));
        if self.sessions.contains_key(session_id) {
            if event.stop_reason == "end_turn"
                && let Some(usage) = self.session_usage.get_mut(session_id)
                && usage
                    .rate_limit
                    .as_ref()
                    .and_then(|limit| limit.get("status"))
                    == Some(&json!("rejected"))
            {
                usage.rate_limit = None;
            }
            if event.stop_reason == "timeout" {
                self.agent_status
                    .insert(event.agent_id.clone(), json!("error"));
            }
            self.last_error_after_stop(session_id, &event.stop_reason);
            if let Some(session) = self.sessions.get_mut(session_id) {
                session.opencode_notice = None;
            }
        }
        if self.indexed(session_id) {
            fx.push(Effect::PersistSession {
                session_id: session_id.to_owned(),
            });
        }
        let Some(session) = self.sessions.get(session_id) else {
            return;
        };
        let turn_id = session.open_turn_id.clone().filter(|id| !id.is_empty());
        if turn_id.is_none() && !session.active_turn {
            return;
        }
        fx.push(Effect::EndTurn(TurnEnd {
            session_id: session_id.to_owned(),
            stop_reason: Some(event.stop_reason),
            turn_id,
        }));
    }

    /// An error ends the open turns of `session_id`, or of every chat of the agent. The end of each
    /// follows, and finds its chat closed already.
    pub(super) fn note_failing(&mut self, agent_id: &str, session_id: Option<&str>) {
        let sessions = self.sessions.values();
        let named = sessions.filter(|session| match session_id {
            Some(id) => session.id == id,
            None => session.agent_id == agent_id,
        });
        let busy = named.filter(|session| session.turn_busy());
        self.book.failing.extend(busy.map(|session| session.id.clone()));
    }

    fn note_failure(&mut self, event: &PromptCompleteEvent) {
        let id = event.session_id.as_str();
        let is_closed = self.book.failing.remove(id)
            && self.sessions.get(id).is_some_and(|session| !session.turn_busy());
        let in_circles = event.error.as_ref().and_then(Circles::of);
        if in_circles.is_none() {
            self.leave_circles(id);
        }
        if !is_failure(Some(&event.stop_reason)) {
            if let Some(failed) = self.book.failed.get_mut(id) {
                failed.is_last = false;
            }
            return;
        }
        let code = event.error.as_ref().and_then(|error| error["providerCode"].as_str());
        let failed = self.book.failed.entry(id.to_owned()).or_default();
        failed.unnoted += u64::from(is_closed);
        failed.is_last = true;
        failed.at_limit = matches!(code, Some("provider_quota_exceeded" | "provider_session_limit"));
        failed.in_circles = in_circles;
    }

    /// The chat went on since the host stopped a turn that went in circles, here or on another device,
    /// so that is not how it stands any more.
    pub(super) fn leave_circles(&mut self, session_id: &str) {
        let Some(session) = self.sessions.get_mut(session_id) else { return };
        if session.last_error_data.as_ref().and_then(Option::as_ref).and_then(Circles::of).is_some() {
            session.last_error = Some(None);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
    }

    /// How the last turn of the chat failed. None when it ended well, or nobody here saw its end.
    pub fn last_failure(&self, session_id: &str) -> Option<&Failed> {
        self.book.failed.get(session_id).filter(|failed| failed.is_last)
    }

    /// How many turns of the chat ended without a turn-end notice.
    pub fn unnoted_ends(&self, session_id: &str) -> u64 {
        self.book.failed.get(session_id).map_or(0, |failed| failed.unnoted)
    }

    /// The deferred close `scheduleTurnEnd` runs: only the turn it was
    /// scheduled for, or an `activeTurn`-only session when it named none.
    pub(crate) fn on_turn_end(&mut self, end: TurnEnd, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        let session_id = end.session_id.as_str();
        let Some(session) = self.sessions.get(session_id) else {
            return;
        };
        let open = session.open_turn_id.as_deref().filter(|id| !id.is_empty());
        let closes = match end.turn_id.as_deref() {
            Some(turn_id) => open == Some(turn_id),
            None => session.active_turn && open.is_none(),
        };
        if !closes {
            return;
        }
        finalize_streaming(self.messages.get_mut(session_id));
        let seq = self
            .turn_end_notices
            .get(session_id)
            .and_then(|notice| notice.get("seq"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        self.turn_end_notices.insert(
            session_id.to_owned(),
            json!({ "seq": seq + 1.0, "stopReason": end.stop_reason }),
        );
        // Another device can have started a turn since.
        let other = self.other_open_turn(session_id);
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.active_turn = other.is_some();
            session.open_turn_id = other;
        }
        if let Some(reason) = &end.stop_reason {
            self.last_error_after_stop(session_id, reason);
        }
        self.forget_prompt_turn(session_id);
        if self.indexed(session_id) {
            fx.push(Effect::PersistSession {
                session_id: session_id.to_owned(),
            });
        }
        self.flush_next_queued_prompt(session_id, env, fx);
        self.resume_send_now(session_id, env, fx);
    }

    pub(crate) fn on_agent_working(
        &mut self,
        event: AgentWorkingEvent,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let report = self.book.next_report();
        self.book
            .host_reports
            .entry((event.session_id.clone(), event.agent_id.clone()))
            .or_default()
            .working = Some((event.working, report));
        let Some(session) = self
            .sessions
            .get_mut(&event.session_id)
            .filter(|session| session.agent_id == event.agent_id)
        else {
            return;
        };
        if session.agent_working.unwrap_or(false) == event.working {
            return;
        }
        session.agent_working = Some(event.working);
        fx.push(Effect::info(
            "acp-store.agentWorking",
            format!(
                "Agent {} working on session {} outside a prompt turn",
                if event.working { "started" } else { "stopped" },
                event.session_id
            ),
        ));
        if !event.working {
            self.flush_next_queued_prompt(&event.session_id, env, fx);
            // A send-now (or a steer's fallback) waiting on that work goes now,
            // as at a turn end.
            self.resume_send_now(&event.session_id, env, fx);
        }
    }

    pub(crate) fn on_background_commands(&mut self, event: BackgroundCommandsEvent) {
        let key = (event.session_id.clone(), event.agent_id.clone());
        let held_revision = self
            .book
            .host_reports
            .get(&key)
            .and_then(|reports| reports.background_commands.as_ref())
            .and_then(|(list, _)| js::finite(list.get("revision")));
        if held_revision.is_some_and(|held| event.revision <= held) {
            return;
        }
        let list = json!({ "revision": event.revision, "commands": event.commands });
        let report = self.book.next_report();
        self.book
            .host_reports
            .entry(key)
            .or_default()
            .background_commands = Some((list, report));
        let Some(session) = self
            .sessions
            .get_mut(&event.session_id)
            .filter(|session| session.agent_id == event.agent_id)
        else {
            return;
        };
        let next = json!({
            "agentId": event.agent_id,
            "revision": event.revision,
            "commands": event.commands,
        });
        // `newerBackgroundCommands`: another agent's list is stale; the same
        // agent's list wins only with a newer revision.
        let newer = match &session.background_commands {
            None => true,
            Some(held) => {
                held.get("agentId") != next.get("agentId")
                    || js::finite(held.get("revision")).is_some_and(|held| event.revision > held)
            }
        };
        if newer {
            session.background_commands = Some(next);
        }
    }
}
