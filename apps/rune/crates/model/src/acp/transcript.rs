//! Session events that build the transcript: the user's prompt echo, the
//! agent's streamed chunks, and the plan, command, title and usage updates.
//! Port of the handlers in `slices/transcript.ts`; tool calls are in
//! `tool_call.rs`.

use serde::Deserialize;
use serde_json::{Value, json};

use super::types::{
    ChatMessage, Compaction, LogPoint, Object, OpencodeNotice, PlanEntry, Replaying, Role, Session,
    SessionStatus, Usage, nullable,
};
use super::wire_display::wire_blocks_to_display_with_skills;
use super::{Effect, Env, State, clamp, js, subagent};

/// Id prefix of records spliced in from the session a chat switched away
/// from. They are history, never this session's live tail.
const SWITCH_SPLICE_ID_PREFIX: &str = "switch-splice:";
const READ_ONLY_GUARD_OPEN: &str = "<<<TERMUL_READ_ONLY_GUARD>>>";
const READ_ONLY_GUARD_CLOSE: &str = "<<<END_TERMUL_READ_ONLY_GUARD>>>";
const HANDOFF_PREFIX: &str = "# Conversation handoff\n\n";
const HANDOFF_DRAFT_SEP: &str = "\n\n---\n\n";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPromptEvent {
    pub session_id: String,
    #[serde(default)]
    pub turn_id: Option<String>,
    #[serde(default)]
    pub content: Option<Vec<Value>>,
    /// What a crew member was told with it of their work elsewhere (`crew_knows`).
    #[serde(default)]
    pub knows: Option<Value>,
    /// The messenger on the person's phone it was written in (`crew_via`).
    #[serde(default)]
    pub via: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageChunkEvent {
    pub session_id: String,
    pub role: Role,
    pub content: Value,
    #[serde(default)]
    pub message_id: Option<String>,
    /// The subagent dispatch that wrote this chunk.
    #[serde(default)]
    pub parent_tool_call_id: Option<String>,
    /// The parent agent that sent a subagent this `user` chunk (`subagent_send`).
    #[serde(default)]
    pub sender: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallEvent {
    pub session_id: String,
    pub tool_call: Object,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallUpdateEvent {
    pub session_id: String,
    pub update: Object,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Plan {
    #[serde(default)]
    pub entries: Option<Vec<PlanEntry>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanUpdateEvent {
    pub session_id: String,
    pub plan: Plan,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandsUpdateEvent {
    pub session_id: String,
    #[serde(default)]
    pub available_commands: Option<Vec<Value>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionNotice {
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryNotice {
    pub attempt: f64,
    #[serde(default)]
    pub next_retry_at: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfoUpdateEvent {
    pub session_id: String,
    /// Absent: no change. `null`: the agent cleared it.
    #[serde(default, with = "nullable")]
    pub title: Option<Option<String>>,
    #[serde(default)]
    pub compaction: Option<CompactionNotice>,
    /// Absent: no change. `null`: clear the retry line.
    #[serde(default, with = "nullable")]
    pub retry: Option<Option<RetryNotice>>,
    /// Absent: no change. `null`: the goal is cleared.
    #[serde(default, with = "nullable")]
    pub goal: Option<Option<Value>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageUpdateEvent {
    pub session_id: String,
    pub used: f64,
    pub size: f64,
    #[serde(default)]
    pub cost: Option<Value>,
    #[serde(default)]
    pub rate_limit: Option<Value>,
    #[serde(default)]
    pub limit_reached: Option<Value>,
    /// The agent reports once per turn.
    #[serde(default)]
    pub per_turn: bool,
    /// The count is from before a compaction.
    #[serde(default)]
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayloadMetadata {
    #[serde(default)]
    pub last_seq: Option<f64>,
}

/// The parts of an installed history payload the watermark reads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPayload {
    pub metadata: PayloadMetadata,
    #[serde(default)]
    pub messages: Vec<Value>,
    #[serde(default)]
    pub tool_calls: Option<Value>,
    /// The durable agent switch markers, which share the timeline's seqs.
    #[serde(default)]
    pub switches: Option<Value>,
}

impl HistoryPayload {
    /// The payload's restorable tool calls: objects with a non-empty id.
    fn tool_calls(&self) -> impl Iterator<Item = &Object> {
        self.tool_calls
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .filter(|call| {
                call.get("toolCallId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| !id.is_empty())
            })
    }

    /// `maxPayloadSeq`, without the switch markers (ported with the switch).
    fn max_seq(&self) -> f64 {
        let messages = self
            .messages
            .iter()
            .filter_map(|m| js::finite(m.get("seq")));
        let calls = self.tool_calls().filter_map(|c| js::finite(c.get("seq")));
        // `normalizedSwitches`: a record with a finite seq and an id.
        let switches = self
            .switches
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|record| {
                record
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| !id.is_empty())
            })
            .filter_map(|record| js::finite(record.get("seq")));
        messages.chain(calls).chain(switches).fold(0.0, f64::max)
    }

    /// `payloadSeqFloor`: above every timeline seq and subagent message seq.
    fn seq_floor(&self) -> f64 {
        let children = self
            .tool_calls()
            .filter_map(|call| call.get("subagentMessages")?.as_array())
            .flatten()
            .filter_map(|message| js::finite(message.get("seq")));
        children.fold(self.max_seq(), f64::max)
    }
}

/// `splitReadOnlyGuard`: the CAP-6 guard text off the front of a user turn,
/// and the blocks the user wrote.
pub(crate) fn split_read_only_guard(mut blocks: Vec<Value>) -> (Option<String>, Vec<Value>) {
    let Some(text) = blocks
        .first()
        .filter(|first| first.get("type").and_then(Value::as_str) == Some("text"))
        .and_then(|first| first.get("text"))
        .and_then(Value::as_str)
    else {
        return (None, blocks);
    };
    if !text.starts_with(READ_ONLY_GUARD_OPEN) {
        return (None, blocks);
    }
    let Some(end) = text.find(READ_ONLY_GUARD_CLOSE) else {
        return (None, blocks);
    };
    let cut = end + READ_ONLY_GUARD_CLOSE.len();
    let guard = text[..cut].to_owned();
    let rest = text[cut..]
        .trim_start_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
        .to_owned();
    if rest.is_empty() {
        blocks.remove(0);
    } else {
        blocks[0]["text"] = json!(rest);
    }
    (Some(guard), blocks)
}

/// `stripHandoffPreamble`: the draft after a handoff summary, `None` when
/// the text is the summary alone. Other text comes back unchanged.
pub(crate) fn strip_handoff_preamble(text: &str) -> Option<String> {
    if !text.starts_with(HANDOFF_PREFIX) {
        return Some(text.to_owned());
    }
    let sep = text.find(HANDOFF_DRAFT_SEP)?;
    let draft = crate::js_trim(&text[sep + HANDOFF_DRAFT_SEP.len()..]);
    (!draft.is_empty()).then(|| draft.to_owned())
}

fn is_text(block: &Value) -> bool {
    block.get("type").and_then(Value::as_str) == Some("text")
}

fn text_of(block: &Value) -> &str {
    block
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn is_splice(message: &ChatMessage) -> bool {
    message.id.starts_with(SWITCH_SPLICE_ID_PREFIX)
}

/// `appendBlocks`: a text chunk grows a trailing text block.
fn append_block(blocks: &mut Vec<Value>, incoming: Value) {
    if is_text(&incoming)
        && let Some(last) = blocks.last_mut().filter(|last| is_text(last))
    {
        // Grow the text in place: rebuilding it per chunk copied the whole reply
        // on every chunk (O(n²) over a long stream, #2951).
        let addition = text_of(&incoming);
        match last.get_mut("text") {
            Some(Value::String(text)) => text.push_str(addition),
            _ => last["text"] = json!(addition),
        }
        return;
    }
    blocks.push(incoming);
}

/// `toolIntervened`: a tool call landed after `message`.
fn tool_intervened(tools: &[Object], message: &ChatMessage) -> bool {
    let Some(seq) = message.seq else {
        return false;
    };
    tools.iter().any(|tool| {
        tool.get("seq")
            .and_then(Value::as_f64)
            .is_some_and(|t| t > seq)
    })
}

/// `hasActiveAssistantTail`: the list ends with a reply to the latest user
/// message, still open for late chunks.
fn has_active_assistant_tail(messages: &[ChatMessage], role: Role) -> bool {
    if role == Role::User {
        return false;
    }
    let Some(last) = messages.last().filter(|last| last.role == role) else {
        return false;
    };
    if last.streaming {
        return true;
    }
    messages
        .iter()
        .rposition(|message| message.role == Role::User)
        .is_some_and(|user| messages.len() - 1 > user)
}

/// `mayStartChunkMessage`.
fn may_start_chunk_message(session: &Session, role: Role) -> bool {
    session
        .open_turn_id
        .as_deref()
        .is_some_and(|id| !id.is_empty())
        || session.replaying().is_some()
        || role != Role::User
}

/// `nextOpencodeNotice`: apply one session-info marker. Absent fields keep
/// the previous notice.
fn next_notice(
    prev: Option<&OpencodeNotice>,
    event: &SessionInfoUpdateEvent,
) -> Option<OpencodeNotice> {
    // `x || undefined`: an empty string is no value.
    let text = |value: &Option<String>| value.clone().filter(|v| !v.is_empty());
    let mut compaction = prev.and_then(|notice| notice.compaction);
    let mut compaction_reason = prev.and_then(|notice| notice.compaction_reason.clone());
    let mut compaction_error = prev.and_then(|notice| notice.compaction_error.clone());
    let mut retry_attempt = prev.and_then(|notice| notice.retry_attempt);
    let mut retry_at = prev.and_then(|notice| notice.retry_at);
    let mut retry_error = prev.and_then(|notice| notice.retry_error.clone());
    let mut changed = false;
    if let Some(notice) = &event.compaction {
        changed = true;
        match notice.status.as_str() {
            "completed" => {
                compaction = None;
                compaction_reason = None;
                compaction_error = None;
            }
            status @ ("started" | "failed") => {
                let failed = status == "failed";
                compaction = Some(if failed { Compaction::Failed } else { Compaction::Started });
                compaction_reason = text(&notice.reason);
                compaction_error = if failed { text(&notice.error_message) } else { None };
            }
            _ => {}
        }
    }
    match &event.retry {
        Some(None) => {
            changed = true;
            retry_attempt = None;
            retry_at = None;
            retry_error = None;
        }
        Some(Some(retry)) => {
            changed = true;
            retry_attempt = Some(retry.attempt);
            // `Date.parse`: a time that does not parse is no time.
            retry_at = retry
                .next_retry_at
                .as_deref()
                .filter(|at| !at.is_empty())
                .and_then(super::date_parse)
                .map(|ms| ms as f64);
            retry_error = text(&retry.error_message);
        }
        None => {}
    }
    if !changed {
        return prev.cloned();
    }
    if compaction.is_none() && retry_attempt.is_none() {
        return None;
    }
    // Optional fields are present only when known, so a plain notice keeps its shape.
    let retrying = retry_attempt.is_some();
    let compacting = compaction.is_some();
    Some(OpencodeNotice {
        compaction,
        retry_attempt,
        retry_at: retry_at.filter(|_| retrying),
        retry_error: retry_error.filter(|_| retrying),
        compaction_reason: compaction_reason.filter(|_| compacting),
        compaction_error: compaction_error.filter(|_| compacting),
    })
}

impl State {
    pub(crate) fn on_user_prompt(
        &mut self,
        event: UserPromptEvent,
        event_seq: Option<f64>,
        env: &mut Env<'_>,
    ) {
        let session_id = event.session_id;
        // An echo citing a turn id proves the host accepted that command,
        // even one the installed history already covers.
        if let Some(turn_id) = event.turn_id.as_deref().filter(|id| !id.is_empty()) {
            self.on_prompt_echo(&session_id, turn_id);
        }
        if self.book.history_covered(&session_id, event_seq) {
            return;
        }
        // The echo of a summary-only handoff shows no user bubble.
        if let Some(turn_id) = event.turn_id.as_deref()
            && self.book.handoff_only_turns.remove(turn_id)
        {
            self.mark_handoff(&session_id);
            return;
        }
        let content = event.content.unwrap_or_default();
        // No client framed what was typed on a phone, so nothing of it is taken for a frame.
        let framed = event.via.is_none();
        let (guard, blocks) = if framed { split_read_only_guard(content) } else { (None, content) };
        // The echo carries the WIRE blocks; the display blocks are what the dedup below
        // compares and what the bubble draws as chips.
        let (display, wire_skills) = if framed { wire_blocks_to_display_with_skills(blocks) } else { (blocks, Vec::new()) };
        let mut content: Vec<Value> = display.into_iter().map(super::pdf_block::prompt_block).collect();
        if let Some(first) = content
            .first()
            .filter(|first| framed && is_text(first) && first.get("text").is_some_and(Value::is_string))
        {
            let text = text_of(first).to_owned();
            match strip_handoff_preamble(&text) {
                None => {
                    if content.len() <= 1 {
                        self.mark_handoff(&session_id);
                        return;
                    }
                    content.remove(0);
                }
                Some(stripped) if stripped != text => content[0]["text"] = json!(stripped),
                Some(_) => {}
            }
        }
        let Some(session) = self.sessions.get(&session_id) else {
            return;
        };
        let list = self
            .messages
            .get(&session_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let turn_id = event.turn_id.filter(|id| !id.is_empty());
        let turn_message_id = turn_id.as_ref().map(|id| format!("turn:{id}"));
        let trailing_user = list
            .iter()
            .rposition(|message| {
                message.role == Role::User
                    && !is_splice(message)
                    && message.rest.get("steered").and_then(Value::as_bool) != Some(true)
            });
        // The row that shows this prompt already.
        let shown = turn_message_id
            .as_ref()
            .and_then(|id| list.iter().rposition(|message| message.id == *id))
            // A row stamped with another turn is another prompt, even with the
            // same text (a second device sending it again): only a row with no
            // turn of its own (an unconfirmed draft) is matched by its text.
            .or_else(|| {
                trailing_user.filter(|&at| {
                    let user = &list[at];
                    let other_turn = turn_message_id
                        .as_ref()
                        .is_some_and(|id| user.id.starts_with("turn:") && user.id != *id);
                    !other_turn && user.blocks == content
                })
            });
        let duplicate = shown.is_some();
        // Replayed echoes are history, no proof that a turn runs.
        let live = session.replaying().is_none() && session.status != SessionStatus::Closed;
        let mark_turn_active = !duplicate && !session.turn_busy() && live;
        let stopped = matches!(session.status, SessionStatus::Error | SessionStatus::Closed)
            || self.agent_status.get(&session.agent_id).and_then(Value::as_str) == Some("error");
        // A subagent's report comes from the host: nobody went on with the chat.
        let goes_on = session.replaying().is_none() && !super::subagent_update::is_subagent_update(&content);
        if goes_on {
            self.book.restarts.set_continued(&session_id, !duplicate && stopped);
        }
        // The error is about an earlier prompt, and its Retry would now send this one.
        let error_outdated = goes_on && !stopped && matches!(session.last_error, Some(Some(_)));
        let mut message = ChatMessage {
            id: turn_message_id.clone().unwrap_or_else(|| env.new_id("msg")),
            role: Role::User,
            blocks: content,
            streaming: false,
            timestamp: env.now,
            seq: Some(self.book.next_seq()),
            host_seq: event_seq,
            message_id: None,
            read_only_guard: guard,
            rest: Object::new(),
        };
        super::turn::keep_wire_skills(&mut message.rest, wire_skills);
        if let Some(turn_id) = turn_id.as_deref() {
            if live {
                self.note_other_turn(&session_id, turn_id);
            }
        }
        self.book.history.turn_began(&session_id, turn_id.as_deref());
        if let Some(at) = shown {
            // The bubble this client drew when it sent the prompt cannot have it.
            if let Some(row) = self.messages.get_mut(&session_id).and_then(|rows| rows.get_mut(at)) {
                crate::crew_knows::keep(&mut row.rest, event.knows);
                crate::crew_via::keep(&mut row.rest, event.via);
            }
            return;
        }
        crate::crew_knows::keep(&mut message.rest, event.knows);
        crate::crew_via::keep(&mut message.rest, event.via);
        self.messages
            .entry(session_id.clone())
            .or_default()
            .push(message);
        if error_outdated && let Some(session) = self.sessions.get_mut(&session_id) {
            session.last_error = Some(None);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
        self.leave_circles(&session_id);
        if mark_turn_active && let Some(session) = self.sessions.get_mut(&session_id) {
            session.active_turn = true;
            if turn_message_id.is_some() {
                session.open_turn_id = turn_message_id;
            }
        }
    }

    pub(crate) fn on_message_chunk(
        &mut self,
        event: MessageChunkEvent,
        event_seq: Option<f64>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let agent = event.role == Role::Agent;
        if self.collect_chunk(&event.session_id, agent, &event.content) {
            return;
        }
        if event
            .parent_tool_call_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
        {
            self.on_subagent_chunk(event, event_seq, env, fx);
            return;
        }
        let session_id = event.session_id;
        if self.book.history_covered(&session_id, event_seq) {
            return;
        }
        let Some(session) = self.sessions.get(&session_id) else {
            return;
        };
        if session.status == SessionStatus::Closed && session.replaying().is_none() {
            return;
        }
        let role = event.role;
        let content = clamp::content_block(event.content);
        let server_replay_window = env.server_history && session.replaying().is_some();
        if session.replaying() == Some(Replaying::Pending) && !env.server_history {
            if is_text(&content) && crate::js_trim(text_of(&content)).is_empty() {
                return;
            }
            let message = ChatMessage {
                id: env.new_id("msg"),
                role,
                blocks: vec![content],
                streaming: true,
                timestamp: env.now,
                seq: Some(self.book.next_seq()),
                host_seq: None,
                message_id: event.message_id,
                read_only_guard: None,
                rest: Object::new(),
            };
            let messages = self.messages.entry(session_id.clone()).or_default();
            messages.retain(is_splice);
            messages.push(message);
            let calls = self.tool_calls.entry(session_id.clone()).or_default();
            calls.retain(|call| {
                call.get("toolCallId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.starts_with(SWITCH_SPLICE_ID_PREFIX))
            });
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.replaying = Some(Some(Replaying::Streaming));
            }
            return;
        }
        if let Some(open) = super::steer_late::continued(&mut self.messages, self.tool_calls.get(&session_id), &session_id, role, event.message_id.as_deref()) {
            append_block(&mut open.blocks, content);
            open.streaming = true;
            return;
        }
        let list = self
            .messages
            .get(&session_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let tools = self
            .tool_calls
            .get(&session_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let last = list.last();
        let tagged = event.message_id.as_deref().is_some_and(|id| !id.is_empty());
        let last_id = last.and_then(|last| last.message_id.as_ref());
        let same_message_id = tagged && last_id == event.message_id.as_ref();
        let id_blocks_heuristic = tagged && last_id != event.message_id.as_ref();
        let mergeable = last
            .filter(|last| last.role == role && !is_splice(last) && !tool_intervened(tools, last));
        let heuristic_merge = !id_blocks_heuristic
            && mergeable.is_some_and(|last| {
                last.streaming || (!server_replay_window && has_active_assistant_tail(list, role))
            });
        if mergeable.is_some() && (same_message_id || heuristic_merge) {
            let last = self
                .messages
                .get_mut(&session_id)
                .and_then(|list| list.last_mut())
                .expect("the merge target exists");
            append_block(&mut last.blocks, content);
            last.streaming = true;
            if last.message_id.is_none() {
                last.message_id = event.message_id;
            }
            return;
        }
        if !may_start_chunk_message(session, role) {
            return;
        }
        if is_text(&content) && text_of(&content).is_empty() {
            return;
        }
        let message = ChatMessage {
            id: env.new_id("msg"),
            role,
            blocks: vec![content],
            streaming: true,
            timestamp: env.now,
            seq: Some(self.book.next_seq()),
            host_seq: event_seq,
            message_id: event.message_id,
            read_only_guard: None,
            rest: Object::new(),
        };
        self.messages.entry(session_id).or_default().push(message);
    }

    /// `appendSubagentChunk`: a subagent's text joins its dispatch call,
    /// never the main reply. It follows the tool-event coverage rule, since
    /// the open turn's attach replay rebuilds the dispatch card.
    fn on_subagent_chunk(
        &mut self,
        event: MessageChunkEvent,
        event_seq: Option<f64>,
        env: &mut Env<'_>,
        fx: &mut Vec<Effect>,
    ) {
        let session_id = event.session_id;
        let parent = event.parent_tool_call_id.unwrap_or_default();
        if self.book.history_covered_tool(&session_id, event_seq) {
            return;
        }
        let replay_seq = self.book.live_turn_replay_seq(&session_id, event_seq);
        let Some(session) = self.sessions.get(&session_id) else {
            return;
        };
        if session.status == SessionStatus::Closed && session.replaying().is_none() {
            return;
        }
        let Some((text, sender)) = subagent::chunk_text(event.role == Role::Agent, &event.content, event.sender.as_ref()) else {
            return;
        };
        let calls = self
            .tool_calls
            .get(&session_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let Some(idx) = calls.iter().position(|call| {
            call.get("toolCallId").and_then(Value::as_str) == Some(parent.as_str())
        }) else {
            subagent::log_orphan(&mut self.book, fx, &parent, &session_id);
            return;
        };
        let seq = replay_seq.unwrap_or_else(|| self.book.next_seq());
        let mut call = calls[idx].clone();
        let message_id = event.message_id.map(Value::String);
        subagent::with_text(&mut call, text, (seq, env.now, message_id.as_ref(), sender), calls);
        if let Some(calls) = self.tool_calls.get_mut(&session_id) {
            calls[idx] = call;
        }
    }

    fn accepts(&self, session_id: &str) -> bool {
        self.sessions
            .get(session_id)
            .is_some_and(Session::accepts_transcript_events)
    }

    pub(crate) fn on_plan_update(&mut self, event: PlanUpdateEvent) {
        let entries = event.plan.entries.unwrap_or_default();
        if entries.is_empty() {
            self.plans.remove(&event.session_id);
        } else if self.accepts(&event.session_id) {
            self.plans.insert(event.session_id, entries);
        }
    }

    /// `withCommands`: install the list unless a newer record of the same
    /// log incarnation set the one held.
    pub(crate) fn on_commands_update(
        &mut self,
        event: CommandsUpdateEvent,
        point: Option<LogPoint>,
    ) {
        let session_id = event.session_id;
        if !self.accepts(&session_id) {
            return;
        }
        if let (Some(point), Some(held)) = (&point, self.commands_seq.get(&session_id))
            && !point.is_after(held)
            && point.seq < held.seq
        {
            return;
        }
        self.commands.insert(
            session_id.clone(),
            event.available_commands.unwrap_or_default(),
        );
        match point {
            Some(point) => {
                self.commands_seq.insert(session_id, point);
            }
            None => {
                self.commands_seq.remove(&session_id);
            }
        }
    }

    pub(crate) fn on_session_info_update(
        &mut self,
        event: SessionInfoUpdateEvent,
        fx: &mut Vec<Effect>,
    ) {
        self.note_opencode_status(&event, fx);
        let Some(session) = self.sessions.get_mut(&event.session_id) else {
            return;
        };
        let next = next_notice(session.opencode_notice.as_ref(), &event);
        let notice_changed = session.opencode_notice != next;
        let Some(title) = event.title.clone() else {
            if notice_changed {
                session.opencode_notice = next;
            }
            return;
        };
        session.title = title;
        session.opencode_notice = next;
        let indexed = self.session_index.iter().any(|entry| {
            entry.get("id").and_then(Value::as_str) == Some(event.session_id.as_str())
        });
        if indexed {
            fx.push(Effect::PersistSession {
                session_id: event.session_id,
            });
        }
    }

    pub(crate) fn on_usage_update(&mut self, event: UsageUpdateEvent, env: &mut Env<'_>) {
        let reports_tokens = event.used.is_finite()
            && event.size.is_finite()
            && event.size > 0.0
            && event.used > 0.0;
        // `rateLimit ?? limitReached`, then JavaScript truthiness.
        let selected = [&event.rate_limit, &event.limit_reached]
            .into_iter()
            .find_map(|limit| limit.as_ref().filter(|limit| !limit.is_null()))
            .cloned();
        let reported_limit = selected.clone().filter(js::truthy);
        if !reports_tokens && reported_limit.is_none() {
            return;
        }
        if !self.accepts(&event.session_id) {
            return;
        }
        let prev = self.session_usage.get(&event.session_id);
        let reported_limit = reported_limit.map(|limit| {
            super::claude_limit::merged(prev.and_then(|p| p.rate_limit.as_ref()), limit, env.now)
        });
        let selected = selected.map(|limit| reported_limit.clone().unwrap_or(limit));
        let next = match reported_limit {
            Some(limit) if !reports_tokens => {
                let base = prev.cloned().unwrap_or(Usage {
                    used: 0.0,
                    size: 0.0,
                    baseline_used: 0.0,
                    cost: None,
                    rate_limit: None,
                    updated_at: None,
                    source: "reported".into(),
                    per_turn: false,
                    stale: false,
                });
                Usage {
                    rate_limit: Some(limit),
                    updated_at: Some(env.now),
                    ..base
                }
            }
            _ => {
                let baseline_used = match prev {
                    _ if event.per_turn => 0.0,
                    Some(prev) if prev.used > 0.0 => prev.baseline_used,
                    _ => event.used,
                };
                let cost = super::history_progress::cost_after(event.cost.as_ref(), prev);
                Usage {
                    used: event.used,
                    size: event.size,
                    baseline_used,
                    cost,
                    rate_limit: match selected {
                        Some(limit) => js::truthy(&limit).then_some(limit),
                        None => prev.and_then(|prev| prev.rate_limit.clone()),
                    },
                    updated_at: Some(env.now),
                    source: "reported".into(),
                    per_turn: event.per_turn,
                    stale: event.stale,
                }
            }
        };
        self.session_usage.insert(event.session_id, next);
    }

    /// `noteHistoryWatermark`: the installed payload covers every live event
    /// up to its last seq, and the local counter moves above it.
    pub(crate) fn note_history_watermark(&mut self, session_id: &str, payload: &HistoryPayload) {
        let watermark = payload
            .metadata
            .last_seq
            .unwrap_or(0.0)
            .max(payload.max_seq());
        if watermark > 0.0 {
            self.book
                .history_watermarks
                .insert(session_id.to_owned(), watermark);
        }
        self.book.live_turn_replay_floors.remove(session_id);
        self.book.rebase_seq(watermark.max(payload.seq_floor()));
    }
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
