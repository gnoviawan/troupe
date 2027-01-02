//! Renderer-shaped session payload materializer for standalone durable history.
//!
//! The standalone `termul-server` persists ACP session events as JSONL records
//! (`SessionPersistence`). `get_session_payload` must reply with the exact
//! `SessionPayload { metadata, messages }` shape the renderer's
//! `loadSessionPayload` consumes (the same shape the desktop
//! `ChatHistoryStore` serves). This module is the PURE fold of durable
//! records into that shape — transport-neutral, no I/O, no clock reads: the
//! output is a deterministic function of the records + metadata so repeated
//! reads produce identical ids, seqs, ordering, and shape (the renderer uses
//! message ids as dedup/merge keys).
//!
//! # Fold semantics (mirror the renderer's live bubbles)
//!
//! - `user_prompt` → a `user` bubble with id `turn:<turnId>` (fallback
//!   `user:seq-<seq>` when the record carries no turn id).
//! - `user_steer` → a `user` bubble with `steered: true` and id
//!   `steer:<steerId>` (fallback `steer:seq-<seq>`). It closes the open
//!   chunk run but is not a turn boundary.
//! - `message_chunk` runs fold into `agent` / `thought` bubbles with id
//!   `snapshot:<role>:<firstSeq>` — the same dialect as the renderer's
//!   `installTransportRecovery`. A run splits on role change, `tool_call`, or
//!   `prompt_complete`; `tool_call_update` NEVER splits (updates preserve the
//!   original card seq). Consecutive text content coalesces into the trailing
//!   text block (`appendBlocks` semantics).
//! - Message `seq` = the run's first record seq; `timestamp` = the run's
//!   first `recorded_at`; `streaming` is always `false` (restored transcripts
//!   never shimmer).
//! - The payload's sibling `toolCalls` array carries the chat's tool calls,
//!   one per `toolCallId` (`fold_tool_call_summaries`): `{toolCallId, kind,
//!   status?, title?, locations?, diffStat?, seq, timestamp,
//!   restoredSummary: false}`, folded with the renderer recovery rule (latest
//!   event carrying a field wins; `seq`/`timestamp` from the first record).
//!   Each renders as a timeline card. The durable DTO holds a masked, bounded
//!   title and the paths — never diff text, output, or raw input. A call
//!   recorded before titles were durable has only its kind and status.
//! - A tail or a page carries the cards of its own message window
//!   ([`keep_window_calls`]). A file change before the window stays as a
//!   path-only SUMMARY (`restoredSummary: true`, no title): it feeds the
//!   Changed files panel and the timeline skips it.
//! - A subagent dispatch (a call whose durable `_meta` carries the host's
//!   `termul/subagent` record) is restored for the whole session: `{toolCallId, kind, status?, seq, timestamp, _meta, content?,
//!   subagentMessages?, restoredSummary: false}` with the latest record, its
//!   bounded text result and the newest text its subagent wrote (subagent
//!   `message_chunk`s) as `{seq, timestamp, text}` messages split at the
//!   subagent's own tool calls, so a reopened chat shows its subagents as a
//!   live one does.
//! - A subagent's own tool calls (their parent is a restored dispatch) are
//!   restored with their masked title and path, newest
//!   [`MAX_RESTORED_CHILD_CALLS`] per subagent, for the subagent panel's
//!   Activity. The timeline hides them under their dispatch.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use troupe_protocol::ws::{PromptKnows, PromptOrigin};

use crate::acp::subagents::SUBAGENT_META_KEY;

mod controls;
mod progress;
mod subagent_messages;
mod turn_usage;

pub(crate) use controls::CONTROLS_RECORD_TYPES;
pub use controls::{ControlsFold, SessionControls};
pub use progress::SessionProgress;
pub use subagent_messages::MaterializedSubagentMessage;
use subagent_messages::SubagentMessages;

use crate::acp::session_persistence::{
    is_file_change_kind, is_subagent_chunk, last_unmatched_user_prompt, PersistedEventRecord,
    PersistedSessionStatus, SessionMetadata, MAX_SUMMARY_PATH_CHARS,
};

/// The renderer session-metadata shape (`SessionIndexEntry` in
/// `acp-history-persistence.ts`). camelCase keys; `agentConfigId` is omitted
/// when absent (never `null`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionPayloadMetadata {
    pub id: String,
    pub agent_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_config_id: Option<String>,
    pub title: String,
    pub cwd: String,
    pub project_id: String,
    pub created_at: u64,
    pub last_activity_at: u64,
    pub message_count: u64,
    pub last_seq: u64,
    /// Identity of the log incarnation `last_seq` belongs to (host-minted;
    /// absent only for a metadata value that carries none). A replay cursor
    /// is `(logEpoch, lastSeq)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_epoch: Option<String>,
    pub status: PersistedSessionStatus,
    /// Issue #838: whether a prompt turn is in progress — the LAST
    /// `user_prompt` still unmatched by `prompt_complete` (later prompts
    /// supersede earlier ones) and the session status is `active`.
    ///
    /// Three states (issue #1192): `true` is a named open turn, `false` says
    /// the turn ended (a completion or host terminator closed it, or the
    /// session is not `active`), and absent means "open but unnameable" — a
    /// prompt with no turn id — so the client derives it from the transcript
    /// tail. Without an explicit `false`, a client cannot tell a finished turn
    /// from no data, and reads a trailing user bubble as a turn still running.
    /// Additive: older clients ignore the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_active: Option<bool>,
    /// How the LAST turn failed, when it ended in an `error`, `timeout` or
    /// `crashed` terminator and nothing newer (a prompt or an agent switch)
    /// followed. A client rebuilds its error banner from it on reopen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_turn_error: Option<LastTurnError>,
    /// Worktree the chat runs in (CAP-4/6). Carried through the materialized
    /// payload so history reopen + post-reload resume preserve the worktree
    /// binding the agent reattaches to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_branch: Option<String>,
    /// Host-recorded model (CAP-3), mirrors the session index entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// The previous session id this session continues from after an in-chat
    /// agent switch (the `agent_switch` marker's `newSessionId` target side).
    /// Mirrors the session index entry so an install can keep the fold's
    /// chain edge on the index projection. Additive: absent on unswitched
    /// chats and older hosts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continued_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    /// `"quick"` when this session is a quick chat. Absent for a project chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The chat lists show this chat as a crew chat. The fold does not know;
    /// `crew::listing::mark_opened` says it. Absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub crew: bool,
}

/// The failure behind the last turn's terminator. `message` and the rest
/// come from the terminator's `error` field and are absent when the host
/// recorded none (a `crashed` terminator, or a log from an older host).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LastTurnError {
    pub stop_reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    /// With `went_in_circles`: how many times the same step came.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<u64>,
    /// What the host made of an OpenCode failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode: Option<crate::acp::opencode_turn::Failure>,
}

/// The renderer `ChatMessage` shape. camelCase keys; `seq` always present
/// (standalone history is seq-native — there is no pre-seq legacy).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MaterializedChatMessage {
    pub id: String,
    pub role: &'static str,
    pub blocks: Vec<Value>,
    pub streaming: bool,
    pub timestamp: u64,
    pub seq: u64,
    /// spec-agent-switch-separator-redesign: a summary-only handoff
    /// `user_prompt` (the record IS the wire preamble — no draft) folds to a
    /// boundary row: it never renders (no visible content) but its turn is
    /// real — the partition keeps the agent reply that follows visible
    /// instead of treating it like a synthetic greeting turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub handoff_boundary: bool,
    /// A `user_steer`: input the agent took into its running turn. The
    /// bubble belongs to that turn instead of opening one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steered: bool,
    /// What the host sent this turn for, as its `user_prompt` says; `None`
    /// for a person's own prompt and in records of older hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PromptOrigin>,
    /// The messenger a person wrote this in, as its `user_prompt` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// What this turn told a crew member of its work in its other chats, as
    /// its `user_prompt` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knows: Option<PromptKnows>,
    /// The tokens of the turn, on its last reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_usage: Option<crate::acp::opencode_turn::TurnUsage>,
    /// The ACP `messageId` of the run, so a live chunk of the same message
    /// joins it after a reattach. Absent in logs that do not fold by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// One materialized agent-switch marker (CAP-2): rendered by the timeline as
/// a borderless `(from icon) → (to icon)` separator with a collapsible
/// handoff summary — never a `ChatMessage`. camelCase keys mirroring
/// `MaterializedChatMessage`'s discipline: `seq` + `timestamp` come from the
/// record envelope. `new_session_id` degrades to an empty string on a corrupt
/// record (never fails the fold).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MaterializedAgentSwitch {
    /// Stable renderer key: `switch:seq-<seq>` (virtualizer key + remount-
    /// sensitive collapse state — the ThoughtGroup stable-key lesson).
    pub id: String,
    pub from_config_id: String,
    pub to_config_id: String,
    pub new_session_id: String,
    pub summary_text: String,
    pub timestamp: u64,
    pub seq: u64,
}

/// A path-only file location in a restored file-change summary (ACP
/// `ToolCallLocation` without `line`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MaterializedToolCallLocation {
    pub path: String,
}

/// Host-computed `+N −N` line counts of a restored file-change summary.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct MaterializedDiffStat {
    pub added: u64,
    pub removed: u64,
}

/// One restored tool call: a card of the chat's own call, a subagent dispatch
/// or a subagent's call, or a file-change summary (renderer `ToolCall` with
/// `restoredSummary: true`). camelCase keys; `status`/`diffStat` are omitted when no record carried them.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MaterializedToolCallSummary {
    pub tool_call_id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Empty (omitted) when no record carried a path.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<MaterializedToolCallLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_stat: Option<MaterializedDiffStat>,
    /// The masked title; absent on a dispatch and on a file-change summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A subagent dispatch: the text result it returned (bounded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
    /// A subagent dispatch: what the subagent wrote, split at its own tool
    /// calls, oldest first (bounded).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subagent_messages: Vec<MaterializedSubagentMessage>,
    /// The first record's seq (the original card placement).
    pub seq: u64,
    /// The first record's `recorded_at`.
    pub timestamp: u64,
    /// A subagent dispatch's latest `termul/subagent` record and its parent
    /// dispatch (`claudeCode.parentToolUseId`).
    #[serde(rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
    /// `true` for a file-change summary the timeline never renders as a
    /// card; `false` for a call that renders as one.
    pub restored_summary: bool,
}

/// The renderer `SessionPayload` shape served by `get_session_payload`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MaterializedSessionPayload {
    pub metadata: SessionPayloadMetadata,
    pub messages: Vec<MaterializedChatMessage>,
    /// Durable agent-switch markers (CAP-2), in seq order. Sibling of
    /// `messages` — never folded into it. Always serialized (as `[]` when
    /// absent) so both transports carry a byte-identical shape; pre-feature
    /// payloads simply materialize an empty array.
    pub switches: Vec<MaterializedAgentSwitch>,
    /// Restored tool calls in first-seq order: every file change and subagent
    /// dispatch of the session, and the other calls of the payload's window. Always serialized (as `[]` when
    /// none) — legacy sessions recorded before the summary fields existed
    /// materialize an empty array.
    pub tool_calls: Vec<MaterializedToolCallSummary>,
    /// The session's last known slash-command list. Both keys are absent
    /// when the host knows of none.
    #[serde(flatten)]
    pub commands: Option<CommandList>,
    /// The session's latest config options, modes and models. All four keys
    /// are absent when no record carried any.
    #[serde(flatten)]
    pub controls: Option<SessionControls>,
    /// The session's newest context usage (`usage`) and plan (`plan`),
    /// however old. Each key is absent when no record carried it.
    #[serde(flatten)]
    pub progress: SessionProgress,
    /// A cursor page reached the first stored message (`Some(true)`), or a
    /// page that still has older stored messages (`Some(false)`). Absent on a
    /// full payload and on a tail. A page always serializes this flag,
    /// including false, so a hidden-only page can keep scrolling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhausted: Option<bool>,
}

/// The newest `commands_update` record's `availableCommands` and seq. The
/// renderer installs a list only when its seq is not older than the one it
/// holds.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommandList {
    pub commands: Value,
    pub commands_seq: u64,
}

impl CommandList {
    /// The list a `commands_update` record carries, `None` when it has none.
    #[must_use]
    pub fn of_record(record: &PersistedEventRecord) -> Option<Self> {
        record
            .payload
            .get("availableCommands")
            .map(|commands| Self {
                commands: commands.clone(),
                commands_seq: record.seq,
            })
    }
}

/// Materialize the renderer-shaped payload for one session from its durable
/// metadata + seq-sorted records. Pure: identical input → identical output.
#[must_use]
pub fn materialize_session_payload(
    metadata: &SessionMetadata,
    records: &[PersistedEventRecord],
) -> MaterializedSessionPayload {
    let (messages, switches) = fold_session_records(records);
    let tool_calls = fold_tool_call_summaries(records);
    let payload_metadata = SessionPayloadMetadata {
        id: metadata.session_id.clone(),
        agent_id: metadata.runtime_agent_id.clone().unwrap_or_default(),
        // The renderer maps `config:<id>` namespaces back to the bare config
        // id; anything else (absent or unprefixed) omits the key.
        agent_config_id: metadata
            .stable_agent_namespace
            .as_deref()
            .and_then(|namespace| namespace.strip_prefix("config:"))
            .map(str::to_string),
        title: metadata
            .title
            .clone()
            .unwrap_or_else(|| "Untitled Chat".to_string()),
        cwd: metadata.cwd.clone(),
        project_id: metadata.project_id.clone().unwrap_or_default(),
        created_at: metadata.created_at,
        last_activity_at: metadata.last_activity_at,
        message_count: messages.len() as u64,
        // Derive the cursor from the replayed records themselves (not the
        // separately-read metadata) so the payload can never advertise a
        // `lastSeq` that disagrees with the messages it carries when a writer
        // lands an event between the metadata read and the replay.
        last_seq: records
            .last()
            .map_or(metadata.last_seq, |record| record.seq),
        log_epoch: metadata.log_epoch.clone(),
        status: metadata.status.clone(),
        // Issue #838: "turn in progress" = the LAST `user_prompt` is still
        // unmatched (see `open_turn_from_records`), derived from the same
        // records the fold used so the payload never disagrees with the
        // messages it carries — and only while the session is `Active`: a
        // `Closed`/`Error` session cannot have a live turn (user-close
        // persists no terminal record, so the prompt stays unmatched but
        // the turn is dead — reporting it active would be self-inconsistent).
        turn_active: payload_turn_active(&metadata.status, records),
        last_turn_error: last_turn_error(records),
        worktree_path: metadata.worktree_path.clone(),
        worktree_branch: metadata.worktree_branch.clone(),
        model_id: metadata.model_id.clone(),
        model_name: metadata.model_name.clone(),
        continued_from: metadata.continued_from.clone(),
        kind: (metadata.kind == crate::acp::session_persistence::SessionKind::Quick)
            .then(|| "quick".to_string()),
        crew: false,
    };
    MaterializedSessionPayload {
        metadata: payload_metadata,
        messages,
        switches,
        tool_calls,
        commands: last_command_list(records),
        controls: ControlsFold::of_records(records).controls(),
        progress: SessionProgress::of_records(records)
            .saved_under(metadata.stable_agent_namespace.as_deref()),
        exhausted: None,
    }
}

#[must_use]
fn last_command_list(records: &[PersistedEventRecord]) -> Option<CommandList> {
    records
        .iter()
        .rev()
        .find(|record| record.type_ == "commands_update")
        .and_then(CommandList::of_record)
}

/// Partially-folded summary state for one `toolCallId`.
struct ToolSummaryFold {
    tool_call_id: String,
    kind: Option<String>,
    status: Option<String>,
    locations: Option<Vec<MaterializedToolCallLocation>>,
    diff_stat: Option<MaterializedDiffStat>,
    /// The latest durable `termul/subagent` record.
    subagent: Option<Value>,
    /// The first durable `claudeCode.parentToolUseId`.
    parent: Option<Value>,
    /// A plan or todo write: the sticky plan panel shows it, not a card.
    plan: bool,
    title: Option<String>,
    content: Option<SummaryContent>,
    /// Subagent text written under this dispatch.
    messages: SubagentMessages,
    seq: u64,
    timestamp: u64,
}

/// The latest array `content` of a tool call. Only a subagent dispatch emits
/// it, so a streaming scan of a long tool log keeps a reference to the line
/// that carried it instead of the (often large) value, and resolves the
/// dispatches' references once the fold is done.
#[derive(Debug, Clone)]
pub(crate) enum SummaryContent {
    Value(Value),
    /// `payload.<key>.content` of the JSONL line at `offset..offset + len`.
    Line {
        offset: u64,
        len: u64,
        key: &'static str,
    },
}

/// The fields of one `toolCall`/`update` object the summary fold reads,
/// borrowed from a parsed record or from a streaming scan's light parse.
pub(crate) struct ToolSummaryFields<'a> {
    pub tool_call_id: &'a str,
    pub kind: Option<&'a Value>,
    pub status: Option<&'a Value>,
    pub locations: Option<&'a Value>,
    pub diff_stat: Option<&'a Value>,
    pub title: Option<&'a Value>,
    pub plan_tool: bool,
    /// Only array content (the fold ignores any other shape).
    pub content: Option<SummaryContent>,
    pub meta: Option<&'a Value>,
}

/// Newest restored tool calls kept per subagent.
pub(crate) const MAX_RESTORED_CHILD_CALLS: usize = 100;

/// The live tool calls a client keeps per session (`MAX_LIVE_TOOL_CALLS` in
/// the React and the Rune store).
pub(crate) const CLIENT_LIVE_TOOL_CALLS: usize = 500;

/// `trimLiveToolCalls`, as both clients run it on an installed payload: over
/// the bound, the oldest finished calls that are not subagent dispatches go,
/// and a file-changing one leaves its summary. A tail runs it on the host, so a
/// chat with hundreds of subagents does not ship tens of thousands of calls
/// that the client drops as soon as it parses them.
pub(crate) fn trim_to_client_bound(calls: &mut Vec<MaterializedToolCallSummary>) {
    let live = calls.iter().filter(|call| !call.restored_summary).count();
    let mut drop = live.saturating_sub(CLIENT_LIVE_TOOL_CALLS);
    calls.retain_mut(|call| {
        let dispatch = call
            .meta
            .as_ref()
            .is_some_and(|meta| meta.get(SUBAGENT_META_KEY).is_some());
        let finished = matches!(call.status.as_deref(), Some("completed" | "failed"));
        if drop == 0 || call.restored_summary || dispatch || !finished {
            return true;
        }
        drop -= 1;
        reduce_to_file_change(call)
    });
}

/// Turn a file-changing call into its path-only summary. `false`, with the
/// call untouched, when it changed no file.
fn reduce_to_file_change(call: &mut MaterializedToolCallSummary) -> bool {
    if !is_file_change_kind(Some(call.kind.as_str())) || call.locations.is_empty() {
        return false;
    }
    call.restored_summary = true;
    call.title = None;
    call.content = None;
    call.subagent_messages.clear();
    call.meta = None;
    true
}

/// Keep the chat's own calls from `first_seq` on, the oldest message the
/// payload carries: an earlier card would render above the window without its
/// turn, and comes with the page that holds it. An earlier file change stays
/// as its summary. Subagent dispatches and their calls are session-wide.
pub(crate) fn keep_window_calls(calls: &mut Vec<MaterializedToolCallSummary>, first_seq: u64) {
    calls.retain_mut(|call| {
        call.seq >= first_seq
            || call.meta.is_some()
            || call.restored_summary
            || reduce_to_file_change(call)
    });
}

/// Incremental form of [`fold_tool_call_summaries`]: feed seq-sorted records
/// (or light-parsed tool fields) one at a time, then [`Self::finish`].
#[derive(Default)]
pub(crate) struct ToolSummaryFolder {
    folds: Vec<ToolSummaryFold>,
    index: std::collections::HashMap<String, usize>,
}

impl ToolSummaryFolder {
    /// Fold one durable record (non-tool records are ignored).
    pub(crate) fn push_record(&mut self, record: &PersistedEventRecord) {
        let key = match record.type_.as_str() {
            "tool_call" => "toolCall",
            "tool_call_update" => "update",
            "message_chunk" if is_subagent_chunk(&record.payload) => {
                fold_subagent_text(&mut self.folds, &self.index, record);
                return;
            }
            _ => return,
        };
        let Some(tool) = record.payload.get(key).and_then(Value::as_object) else {
            return;
        };
        let Some(tool_call_id) = tool.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        self.push_tool(
            key == "toolCall",
            ToolSummaryFields {
                tool_call_id,
                kind: tool.get("kind"),
                status: tool.get("status"),
                locations: tool.get("locations"),
                diff_stat: tool.get("diffStat"),
                title: tool.get("title"),
                plan_tool: tool.get("planTool").and_then(Value::as_bool) == Some(true),
                content: tool
                    .get("content")
                    .filter(|content| content.is_array())
                    .map(|content| SummaryContent::Value(content.clone())),
                meta: tool.get("_meta"),
            },
            record.seq,
            record.recorded_at,
        );
    }

    /// Fold one `toolCall` (`is_tool_call`) or `update` object.
    pub(crate) fn push_tool(
        &mut self,
        is_tool_call: bool,
        tool: ToolSummaryFields<'_>,
        seq: u64,
        recorded_at: u64,
    ) {
        let folds = &mut self.folds;
        let index = &mut self.index;
        let tool_call_id = tool.tool_call_id;
        let slot = match index.get(tool_call_id).copied() {
            Some(slot) => slot,
            None if is_tool_call => {
                index.insert(tool_call_id.to_string(), folds.len());
                folds.push(ToolSummaryFold {
                    tool_call_id: tool_call_id.to_string(),
                    kind: None,
                    status: None,
                    locations: None,
                    diff_stat: None,
                    subagent: None,
                    parent: None,
                    plan: false,
                    title: None,
                    content: None,
                    messages: SubagentMessages::default(),
                    seq,
                    timestamp: recorded_at,
                });
                folds.len() - 1
            }
            // Renderer parity: an update for an unknown id is dropped.
            None => return,
        };
        let fold = &mut folds[slot];
        if let Some(kind) = tool.kind.and_then(Value::as_str) {
            fold.kind = Some(kind.to_string());
        }
        if let Some(status) = tool.status.and_then(Value::as_str) {
            fold.status = Some(status.to_string());
        }
        if let Some(locations) = summary_locations(tool.locations) {
            let kept = crate::acp::session_persistence::tool_extras::keeps_claimed_paths(
                !is_tool_call,
                tool.kind.and_then(Value::as_str),
                summary_diff_stat(tool.diff_stat).is_some(),
                fold.kind.as_deref(),
                fold.diff_stat.is_some(),
                fold.locations.is_some(),
            );
            if !kept {
                fold.locations = Some(locations);
            }
        }
        if let Some(diff_stat) = summary_diff_stat(tool.diff_stat) {
            fold.diff_stat = Some(diff_stat);
        }
        fold.plan |= tool.plan_tool;
        if let Some(title) = tool.title.and_then(Value::as_str) {
            fold.title = Some(title.to_string());
        }
        if let Some(content) = tool.content {
            fold.content = Some(content);
        }
        let meta = tool.meta;
        if let Some(subagent) = meta.and_then(|meta| meta.get(SUBAGENT_META_KEY)) {
            fold.subagent = Some(subagent.clone());
        }
        if fold.parent.is_none() {
            fold.parent = meta
                .and_then(|meta| meta.get("claudeCode"))
                .and_then(|claude| claude.get("parentToolUseId"))
                .cloned();
            let child_seq = fold.seq;
            let parent_slot = fold
                .parent
                .as_ref()
                .and_then(Value::as_str)
                .and_then(|parent| index.get(parent).copied())
                .filter(|parent_slot| *parent_slot != slot);
            if let Some(parent_slot) = parent_slot {
                folds[parent_slot].messages.note_child(child_seq);
            }
        }
    }

    /// Replace every [`SummaryContent::Line`] the finished fold emits (a
    /// subagent dispatch's content) with the value `read` loads.
    pub(crate) fn resolve_dispatch_content<E>(
        &mut self,
        mut read: impl FnMut(u64, u64, &'static str) -> std::result::Result<Option<Value>, E>,
    ) -> std::result::Result<(), E> {
        for fold in &mut self.folds {
            if fold.subagent.is_none() && !crate::acp::session_trace::is_trace(&fold.tool_call_id) {
                continue;
            }
            if let Some(SummaryContent::Line { offset, len, key }) = fold.content {
                fold.content = read(offset, len, key)?.map(SummaryContent::Value);
            }
        }
        Ok(())
    }

    /// The restored summaries (see [`fold_tool_call_summaries`]). Content
    /// still held as a line reference is dropped: resolve it first.
    #[must_use]
    pub(crate) fn finish(self) -> Vec<MaterializedToolCallSummary> {
        finish_tool_summaries(self.folds)
    }
}

/// Fold seq-sorted durable tool records into the restored tool calls.
///
/// Mirrors the renderer's recovery fold (`installTransportRecovery`): a
/// `tool_call` upserts by `toolCallId`, a `tool_call_update` folds into an
/// already-seen id (updates for unknown ids are dropped), and per id the
/// LATEST event carrying a field wins (`kind`, `status`, `locations`,
/// `diffStat`, the subagent record) while `seq`/`timestamp` stay those of
/// the first record. Left out: plan writes, a finished `subagent_start` (its
/// run has a dispatch card), and a subagent's calls past
/// [`MAX_RESTORED_CHILD_CALLS`] that changed no file. Non-tool records are
/// ignored, so callers may pass the full
/// record set or just the tool-call log. Malformed fields degrade (skipped),
/// never fail the fold.
#[must_use]
pub fn fold_tool_call_summaries(
    records: &[PersistedEventRecord],
) -> Vec<MaterializedToolCallSummary> {
    let mut folder = ToolSummaryFolder::default();
    for record in records {
        folder.push_record(record);
    }
    folder.finish()
}

fn finish_tool_summaries(folds: Vec<ToolSummaryFold>) -> Vec<MaterializedToolCallSummary> {
    let dispatches: std::collections::HashSet<&str> = folds
        .iter()
        .filter(|fold| fold.subagent.is_some())
        .map(|fold| fold.tool_call_id.as_str())
        .collect();
    let mut kept_children = std::collections::HashMap::<&str, usize>::new();
    let keep: Vec<bool> = folds
        .iter()
        .rev()
        .map(|fold| {
            let Some(parent) = child_parent(fold, &dispatches) else {
                return true;
            };
            let kept = kept_children.entry(parent).or_default();
            *kept += 1;
            *kept <= MAX_RESTORED_CHILD_CALLS
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let children: std::collections::HashSet<String> = folds
        .iter()
        .filter(|fold| child_parent(fold, &dispatches).is_some())
        .map(|fold| fold.tool_call_id.clone())
        .collect();
    folds
        .into_iter()
        .zip(keep)
        .filter_map(|(fold, keep)| {
            let launched = launched_subagent(&fold);
            if let Some(subagent) = fold.subagent {
                let mut meta = serde_json::json!({ SUBAGENT_META_KEY: subagent });
                if let Some(parent) = fold.parent {
                    meta["claudeCode"] = serde_json::json!({ "parentToolUseId": parent });
                }
                return Some(MaterializedToolCallSummary {
                    tool_call_id: fold.tool_call_id,
                    kind: fold.kind.unwrap_or_else(|| "think".to_string()),
                    status: fold.status,
                    locations: fold.locations.unwrap_or_default(),
                    diff_stat: fold.diff_stat,
                    title: None,
                    content: fold.content.and_then(|content| match content {
                        SummaryContent::Value(value) => Some(value),
                        SummaryContent::Line { .. } => None,
                    }),
                    subagent_messages: fold.messages.finish(),
                    seq: fold.seq,
                    timestamp: fold.timestamp,
                    meta: Some(meta),
                    restored_summary: false,
                });
            }
            // A child past the cap still restores as a file-change summary.
            let child = children.contains(&fold.tool_call_id);
            if keep && child {
                let parent = fold.parent.unwrap_or(Value::Null);
                return Some(MaterializedToolCallSummary {
                    tool_call_id: fold.tool_call_id,
                    kind: fold.kind.unwrap_or_else(|| "other".to_string()),
                    status: fold.status,
                    locations: fold.locations.unwrap_or_default(),
                    diff_stat: fold.diff_stat,
                    title: fold.title,
                    content: None,
                    subagent_messages: Vec::new(),
                    seq: fold.seq,
                    timestamp: fold.timestamp,
                    meta: Some(serde_json::json!({ "claudeCode": { "parentToolUseId": parent } })),
                    restored_summary: false,
                });
            }
            if !child && !fold.plan && !launched {
                let kind = fold.kind.unwrap_or_else(|| "other".to_string());
                // A call recorded before titles were durable says what it did
                // by its kind, which `other` does not.
                let title = fold
                    .title
                    .or_else(|| (kind == "other").then(|| "Tool call".to_string()));
                let trace = match fold.content {
                    Some(SummaryContent::Value(text))
                        if crate::acp::session_trace::is_trace(&fold.tool_call_id) =>
                    {
                        Some(text)
                    }
                    _ => None,
                };
                return Some(MaterializedToolCallSummary {
                    tool_call_id: fold.tool_call_id,
                    kind,
                    status: fold.status,
                    locations: fold.locations.unwrap_or_default(),
                    diff_stat: fold.diff_stat,
                    title,
                    content: trace,
                    subagent_messages: Vec::new(),
                    seq: fold.seq,
                    timestamp: fold.timestamp,
                    meta: None,
                    restored_summary: false,
                });
            }
            let kind = fold
                .kind
                .filter(|kind| is_file_change_kind(Some(kind.as_str())))?;
            let locations = fold.locations?;
            Some(MaterializedToolCallSummary {
                tool_call_id: fold.tool_call_id,
                kind,
                status: fold.status,
                locations,
                diff_stat: fold.diff_stat,
                title: None,
                content: None,
                subagent_messages: Vec::new(),
                seq: fold.seq,
                timestamp: fold.timestamp,
                meta: None,
                restored_summary: true,
            })
        })
        .collect()
}

/// A finished call of Troupe's `subagent_start` tool. The run it launched has
/// its own dispatch card, and the run id that pairs the two is in the call's
/// output, which is not durable.
fn launched_subagent(fold: &ToolSummaryFold) -> bool {
    let Some(title) = fold.title.as_deref().map(str::trim) else {
        return false;
    };
    let name = title.split(" (").next().unwrap_or(title);
    fold.status.as_deref() == Some("completed")
        && matches!(
            name,
            "subagent_start"
                | "mcp__troupe__subagent_start"
                | "troupe: subagent_start"
                | "troupe.subagent_start"
        )
}

/// The dispatch a subagent's own call belongs to: its parent, when that
/// parent is a restored dispatch. Other calls are not restored as children.
fn child_parent<'a>(
    fold: &ToolSummaryFold,
    dispatches: &std::collections::HashSet<&'a str>,
) -> Option<&'a str> {
    if fold.subagent.is_some() {
        return None;
    }
    let parent = fold.parent.as_ref()?.as_str()?;
    dispatches.get(parent).copied()
}

/// Add a subagent's text chunk (or a host-attributed parent follow-up message)
/// to its dispatch, as the renderer's `appendSubagentChunk` does live: agent
/// text, or `user` text carrying a non-empty `sender`, for a known dispatch.
fn fold_subagent_text(
    folds: &mut [ToolSummaryFold],
    index: &std::collections::HashMap<String, usize>,
    record: &PersistedEventRecord,
) {
    let payload = &record.payload;
    let role = payload.get("role").and_then(Value::as_str);
    let sender = payload
        .get("sender")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let keep = match role {
        None | Some("agent") => sender.is_none(),
        Some("user") => sender.is_some(),
        _ => false,
    };
    if !keep {
        return;
    }
    let Some(content) = payload.get("content") else {
        return;
    };
    if content.get("type").and_then(Value::as_str) != Some("text") {
        return;
    }
    let Some(text) = content
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    else {
        return;
    };
    let Some(slot) = payload
        .get("parentToolCallId")
        .and_then(Value::as_str)
        .and_then(|id| index.get(id))
    else {
        return;
    };
    let message_id = payload.get("messageId").and_then(Value::as_str);
    folds[*slot]
        .messages
        .push(text, record.seq, record.recorded_at, message_id, sender);
}

/// Path-only locations from a durable record; `None` when absent or when no
/// entry carries a usable path (non-empty, within the persist-time bound).
fn summary_locations(value: Option<&Value>) -> Option<Vec<MaterializedToolCallLocation>> {
    let locations: Vec<MaterializedToolCallLocation> = value?
        .as_array()?
        .iter()
        .filter_map(|location| location.get("path").and_then(Value::as_str))
        .filter(|path| !path.is_empty() && path.chars().count() <= MAX_SUMMARY_PATH_CHARS)
        .map(|path| MaterializedToolCallLocation {
            path: path.to_string(),
        })
        .collect();
    (!locations.is_empty()).then_some(locations)
}

/// `{added, removed}` from a durable record; `None` unless both are
/// non-negative integers.
fn summary_diff_stat(value: Option<&Value>) -> Option<MaterializedDiffStat> {
    let value = value?;
    Some(MaterializedDiffStat {
        added: value.get("added")?.as_u64()?,
        removed: value.get("removed")?.as_u64()?,
    })
}

/// Issue #838: the open turn id — the turn-id of the LAST `user_prompt`
/// when it has no matching `prompt_complete` before the log ends. `None`
/// when the last prompt completed (or no prompt exists). Only the last
/// prompt can be open: an earlier unmatched `user_prompt` was superseded —
/// a newer prompt was durably accepted — or abandoned by an `agent_switch`,
/// so it can never emit `prompt_complete` again and must not hold
/// `turn_active`. A trailing `user_prompt` without a usable turn id is open
/// but unnameable: `Some(None)` from the shared scan maps to `None` here
/// (the client derives those from the transcript tail).
///
/// Delegates to `last_unmatched_user_prompt` — the same sequential scan the
/// shutdown `interrupted` marker uses — so payload liveness and the marker
/// predicate can never disagree about which turn is still open.
fn open_turn_from_records(records: &[PersistedEventRecord]) -> Option<String> {
    let pending = last_unmatched_user_prompt(records)?;
    pending
        .and_then(Value::as_str)
        .filter(|turn_id| !turn_id.is_empty())
        .map(str::to_string)
}

/// The payload's `turn_active` (issue #838, #1192). `Some(false)` is explicit:
/// the turn ended, so a client must not read the transcript tail as an open
/// turn. `None` keeps the legacy hand-off for an open prompt without a turn id.
fn payload_turn_active(
    status: &PersistedSessionStatus,
    records: &[PersistedEventRecord],
) -> Option<bool> {
    if *status != PersistedSessionStatus::Active {
        return Some(false);
    }
    match last_unmatched_user_prompt(records) {
        None => Some(false),
        Some(_) if open_turn_from_records(records).is_some() => Some(true),
        // Open but unnameable: the client derives it from the transcript tail.
        Some(_) => None,
    }
}

/// The last turn's failure: the newest turn boundary (`user_prompt`,
/// `prompt_complete` or `agent_switch`) must be a failed terminator. A newer
/// prompt or switch means the failure is no longer the chat's current state.
fn last_turn_error(records: &[PersistedEventRecord]) -> Option<LastTurnError> {
    let boundary = records.iter().rev().find(|record| {
        matches!(
            record.type_.as_str(),
            "user_prompt" | "prompt_complete" | "agent_switch"
        )
    })?;
    if boundary.type_ != "prompt_complete" {
        return None;
    }
    let payload = &boundary.payload;
    let stop_reason = payload.get("stopReason")?.as_str()?;
    if !matches!(stop_reason, "error" | "timeout" | "crashed") {
        return None;
    }
    let error = payload.get("error");
    let text = |key: &str| {
        error
            .and_then(|error| error.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    Some(LastTurnError {
        stop_reason: stop_reason.to_string(),
        message: text("message"),
        code: error
            .and_then(|error| error.get("code"))
            .and_then(Value::as_i64),
        provider_code: text("providerCode"),
        times: error
            .and_then(|error| error.get("times"))
            .and_then(Value::as_u64),
        opencode: crate::acp::opencode_turn::Failure::of_record(error),
    })
}

/// Outcome of stripping a handoff preamble from a `user_prompt` text block
/// (spec-agent-switch-separator-redesign). Shared by the materialize fold and
/// `derive_title` so both consumers apply the exact same wire framing rule.
pub(crate) enum HandoffText {
    /// Keep the block, but its text is replaced by the extracted draft.
    Draft(String),
    /// The block IS the summary — drop the block (row drops if nothing else).
    Dropped,
}

/// Strip a `# Conversation handoff\n\n…\n\n---\n\n<draft>` wire preamble.
/// `None` for non-handoff text. Requires the producer's exact `header +
/// "\n\n"` prefix so user-authored text merely beginning with the header
/// line is left untouched.
pub(crate) fn strip_handoff_display_text(text: &str) -> Option<HandoffText> {
    let body = text.strip_prefix("# Conversation handoff\n\n")?;
    Some(match body.split_once("\n\n---\n\n") {
        Some((_, draft)) => {
            let draft = draft.trim();
            if draft.is_empty() {
                HandoffText::Dropped
            } else {
                HandoffText::Draft(draft.to_string())
            }
        }
        // Handoff framing without the draft separator → the whole block is
        // the summary (a summary-only switch prompt).
        None => HandoffText::Dropped,
    })
}

/// The part `key` of a `user_prompt` record. One this build cannot read counts
/// as none: the prompt itself is still shown.
fn prompt_part<T: DeserializeOwned>(payload: &Value, key: &str) -> Option<T> {
    T::deserialize(payload.get(key)?).ok()
}

/// Whether the words of a `user_prompt` came in from a phone. Somebody else may have written them, so
/// what looks like a frame of Troupe in them is text, and it is never taken out.
pub(crate) fn is_from_a_phone(payload: &Value) -> bool {
    payload.get("via").is_some_and(|via| !via.is_null())
}

/// Fold seq-sorted durable records into renderer bubbles + switch markers
/// (CAP-2). The message fold is unchanged from the pre-switch semantics; the
/// `agent_switch` arm additionally collects the marker into the sibling
/// `switches` array and splits any open `message_chunk` run so the new
/// agent's first chunk opens a fresh bubble.
pub(crate) fn fold_session_records(
    records: &[PersistedEventRecord],
) -> (Vec<MaterializedChatMessage>, Vec<MaterializedAgentSwitch>) {
    let mut messages: Vec<MaterializedChatMessage> = Vec::new();
    let mut switches: Vec<MaterializedAgentSwitch> = Vec::new();
    let mut open_role: Option<&'static str> = None;
    let mut open_id: Option<u64> = None;

    for record in records {
        match record.type_.as_str() {
            "agent_switch" => {
                // Split boundary: the new agent's first chunk opens a fresh
                // bubble (never coalesced into the old agent's run). The
                // marker itself is NOT a message.
                open_role = None;
                let payload_str = |key: &str| {
                    record
                        .payload
                        .get(key)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                };
                switches.push(MaterializedAgentSwitch {
                    id: format!("switch:seq-{}", record.seq),
                    from_config_id: payload_str("fromConfigId"),
                    to_config_id: payload_str("toConfigId"),
                    // Corrupt-record degradation: missing `newSessionId`
                    // degrades to empty — never panics; CAP-7 resolution
                    // (story 3) treats missing as unresolved.
                    new_session_id: payload_str("newSessionId"),
                    summary_text: payload_str("summaryText"),
                    timestamp: record.recorded_at,
                    seq: record.seq,
                });
            }
            "user_prompt" => {
                open_role = None;
                let turn_id = record
                    .payload
                    .get("turnId")
                    .and_then(Value::as_str)
                    .filter(|turn_id| !turn_id.is_empty());
                let id = turn_id.map_or_else(
                    || format!("user:seq-{}", record.seq),
                    |turn_id| format!("turn:{turn_id}"),
                );
                let mut blocks = record
                    .payload
                    .get("content")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                // spec-agent-switch-separator-redesign: pre-fix handoff
                // prompts persisted the wire framing (`summary --- draft`)
                // as the user bubble — strip the preamble on materialize so
                // legacy records replay the draft only. Only the FIRST block
                // of a `user_prompt` can carry it (summary-only prompts have
                // no draft: the row folds away unless attachments follow).
                // Gate on the producer's exact `header + "\n\n"` prefix — a
                // bare `starts_with` would mangle user-authored text that
                // merely begins with the header line.
                // Copy the first block's text out before mutating — the
                // immutable borrow for the check cannot overlap the `as_object_mut`.
                let first_text = blocks
                    .first()
                    .filter(|_| !is_from_a_phone(&record.payload))
                    .filter(|b| {
                        b.get("type")
                            .and_then(Value::as_str)
                            .is_none_or(|t| t == "text")
                    })
                    .and_then(|b| b.get("text"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                match first_text.as_deref().and_then(strip_handoff_display_text) {
                    Some(HandoffText::Draft(draft)) => {
                        if let Some(obj) = blocks[0].as_object_mut() {
                            obj.insert("text".to_string(), Value::from(draft));
                        }
                    }
                    Some(HandoffText::Dropped) => {
                        // The first block IS the summary — drop it; keep any
                        // trailing attachment blocks.
                        if !blocks.is_empty() {
                            blocks.remove(0);
                        }
                        if blocks.is_empty() {
                            // Summary-only handoff: emit a boundary row — it
                            // renders nothing but keeps the turn's reply
                            // visible (a switch turn is real, not a hidden
                            // synthetic greeting turn).
                            messages.push(MaterializedChatMessage {
                                id,
                                role: "user",
                                blocks: Vec::new(),
                                streaming: false,
                                timestamp: record.recorded_at,
                                seq: record.seq,
                                handoff_boundary: true,
                                steered: false,
                                origin: None,
                                via: None,
                                knows: None,
                                turn_usage: None,
                                message_id: None,
                            });
                            continue;
                        }
                    }
                    None => {}
                }
                messages.push(MaterializedChatMessage {
                    id,
                    role: "user",
                    blocks,
                    streaming: false,
                    timestamp: record.recorded_at,
                    seq: record.seq,
                    handoff_boundary: false,
                    steered: false,
                    origin: prompt_part(&record.payload, "origin"),
                    via: prompt_part(&record.payload, "via"),
                    knows: prompt_part(&record.payload, "knows"),
                    turn_usage: None,
                    message_id: None,
                });
            }
            // Steered input joins the running turn: a user bubble that closes
            // the open agent run, so the reply after it opens a new bubble.
            "user_steer" => {
                open_role = None;
                let id = record
                    .payload
                    .get("steerId")
                    .and_then(Value::as_str)
                    .filter(|steer_id| !steer_id.is_empty())
                    .map_or_else(
                        || format!("steer:seq-{}", record.seq),
                        |steer_id| format!("steer:{steer_id}"),
                    );
                let blocks = record
                    .payload
                    .get("content")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                messages.push(MaterializedChatMessage {
                    id,
                    role: "user",
                    blocks,
                    streaming: false,
                    timestamp: record.recorded_at,
                    seq: record.seq,
                    handoff_boundary: false,
                    steered: true,
                    origin: None,
                    via: prompt_part(&record.payload, "via"),
                    knows: None,
                    turn_usage: None,
                    message_id: None,
                });
            }
            "message_chunk" if is_subagent_chunk(&record.payload) => {}
            "message_chunk" => {
                let role = if record.payload.get("role").and_then(Value::as_str) == Some("thought")
                {
                    "thought"
                } else {
                    "agent"
                };
                let Some(content) = record
                    .payload
                    .get("content")
                    .filter(|content| !content.is_null())
                else {
                    // Mirrors the renderer's `if (!content) continue`.
                    continue;
                };
                let id = crate::acp::opencode_status::fold_key(&record.payload);
                if open_role == Some(role) && crate::acp::opencode_status::joins(open_id, id) {
                    // Same run still open: coalesce into the trailing bubble
                    // (`appendBlocks` semantics).
                    if let Some(last) = messages.last_mut() {
                        append_block(&mut last.blocks, content);
                    }
                    continue;
                }
                if is_empty_text_block(content) {
                    // Mirrors the renderer: an empty text chunk may never OPEN
                    // a bubble (avoids restoring a flashing empty message).
                    continue;
                }
                open_role = Some(role);
                open_id = id;
                messages.push(MaterializedChatMessage {
                    id: format!("snapshot:{role}:{}", record.seq),
                    role,
                    blocks: vec![content.clone()],
                    streaming: false,
                    timestamp: record.recorded_at,
                    seq: record.seq,
                    handoff_boundary: false,
                    steered: false,
                    origin: None,
                    via: None,
                    knows: None,
                    turn_usage: None,
                    message_id: crate::acp::opencode_status::fold_id(&record.payload)
                        .map(str::to_string),
                });
            }
            // Split boundaries: a tool card or a completed turn forces the
            // following chunk run into a fresh bubble. Issue #842: a
            // synthetic `interrupted` marker is NOT a split — the marker
            // only terminates the *turn*, and any chunk that follows (a
            // resumed/restarted stream) continues the same bubble, so the
            // fold and the incremental `fold_step` stay in agreement.
            "tool_call" | "prompt_complete" if !is_interrupted_marker(record) => {
                open_role = None;
                turn_usage::attach(&mut messages, record);
            }
            // `tool_call_update` never splits (updates preserve the original
            // card seq); every other durable event (session_info_update,
            // mode/plan/commands updates, …) carries no transcript content.
            _ => {}
        }
    }
    (messages, switches)
}

/// `appendBlocks` semantics: text coalesces into a trailing text block; every
/// other block appends.
fn append_block(blocks: &mut Vec<Value>, incoming: &Value) {
    if is_text_block(incoming) {
        if let Some(last) = blocks.last_mut() {
            if is_text_block(last) {
                // Grow the text in place: rebuilding it for every chunk made a
                // long reply cost quadratic time to fold.
                let addition = block_text(incoming);
                match last.get_mut("text") {
                    Some(Value::String(text)) => text.push_str(addition),
                    _ => last["text"] = Value::String(addition.to_string()),
                }
                return;
            }
        }
    }
    blocks.push(incoming.clone());
}

fn is_text_block(block: &Value) -> bool {
    block.get("type").and_then(Value::as_str) == Some("text")
}

fn block_text(block: &Value) -> &str {
    block.get("text").and_then(Value::as_str).unwrap_or("")
}

/// True for a text block whose text is absent or empty (the renderer ignores
/// such a chunk when it would open a new bubble).
pub(crate) fn is_empty_text_block(block: &Value) -> bool {
    is_text_block(block) && block_text(block).is_empty()
}

/// Issue #842: a synthetic `prompt_complete` with `stopReason: "interrupted"`
/// written at server shutdown. It terminates the turn but must not split an
/// open chunk run (see `fold_session_records`).
pub(crate) fn is_interrupted_marker(record: &PersistedEventRecord) -> bool {
    record.type_ == "prompt_complete"
        && record.payload.get("stopReason").and_then(Value::as_str) == Some("interrupted")
}

#[cfg(test)]
mod last_turn_error_props_tests;
#[cfg(test)]
mod tests;
