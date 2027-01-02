package dev.usetroupe.android.core.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.jvm.JvmInline

// The chat index, transcript paging and the per-session cursor model
// (`crates/troupe-protocol/src/ws/payloads.rs`; `src-tauri/src/acp/session_payload.rs`).

/** One entry of `list_persisted_sessions` and of the `chat_history` watch state (`payloads.rs` `PersistedSessionSummary`). */
@Serializable
data class PersistedSessionSummary(
    val storageKey: String,
    val sessionId: SessionId,
    /** `config:<configId>`: the stored agent config to spawn when reopening. */
    val stableAgentNamespace: String? = null,
    /** The live agent at last record; may be stale. Check `list_agents` `ownsSession`. */
    val runtimeAgentId: AgentId? = null,
    val projectId: ProjectId? = null,
    val cwd: String,
    val title: String? = null,
    val titleSource: TitleSource? = null,
    val createdAt: Long,
    /** Use as the chat's updatedAt. */
    val lastActivityAt: Long,
    val status: PersistedSessionStatus,
    val messageCount: Long,
    val toolCount: Long,
    val lastSeq: Long,
    /** In the contract but not written by the host index; use `chat_activity.busy`. */
    val turnActive: Boolean? = null,
    val discovered: Boolean? = null,
    val resumeEligible: Boolean,
    val worktreePath: String? = null,
    val worktreeBranch: String? = null,
    val modelId: String? = null,
    val modelName: String? = null,
    val logEpoch: String? = null,
    /** The session this one continues after an in-chat agent switch. */
    val continuedFrom: SessionId? = null,
    val quickChatId: String? = null,
    val startedBy: String? = null,
    /** `"quick"` for a chat with no project; absent for a project chat. */
    val kind: String? = null,
)

/**
 * `mark_chat_read` request and reply: a chat's shared last-read marker (`payloads.rs`
 * `ChatReadMark` / `ChatReadMarkReply`). Idempotent and monotonic.
 */
@Serializable
data class ChatReadMark(val sessionId: SessionId, val seq: Long, val logEpoch: String? = null)

/**
 * `subscribe` / `open_persisted_session` request (`src-tauri/src/web/ws/subscribe.rs`
 * `SubscribePayload`). No [lastSeq] = live only; `lastSeq = n` replays `n+1..head` first.
 * Send [logEpoch] with every non-zero [lastSeq].
 */
@Serializable
data class SubscribePayload(val sessionId: SessionId, val lastSeq: Long? = null, val logEpoch: String? = null)

/** A request that names one session: `get_session_cursor`, `recover_session_snapshot`, `get_session_payload`. */
@Serializable
data class SessionIdPayload(val sessionId: SessionId)

/**
 * `subscribe` reply (`payloads.rs` `SessionSubscribeReply`). Replay events arrive before it.
 * The pending lists hold the original request payloads still waiting, in queue order.
 */
@Serializable
data class SessionSubscribeReply(
    val sessionId: SessionId,
    val replayed: Long,
    val logEpoch: String,
    val headSeq: Long,
    val pendingPermissions: List<SessionEvent.PermissionRequested>? = null,
    val pendingQuestions: List<SessionEvent.QuestionRequested>? = null,
    val pendingElicitations: List<SessionEvent.ElicitationRequested>? = null,
    val pendingMcpInstalls: List<JsonElement>? = null,
    val comuState: JsonElement? = null,
) {
    // An install request can hold the JSON someone pasted, keys and all.
    override fun toString(): String =
        "SessionSubscribeReply($sessionId, replayed=$replayed, logEpoch=$logEpoch, headSeq=$headSeq, installs=${pendingMcpInstalls?.size})"
}

/**
 * `recover_session_snapshot` reply (`payloads.rs` `SessionSnapshotEvent`): set the cursor to
 * `(logEpoch, watermark)`, the head to [headSeq], and replace the transcript with [events].
 * It also re-registers the live subscription.
 */
@Serializable
data class SessionSnapshot(
    val sessionId: SessionId,
    val watermark: Long,
    val headSeq: Long,
    val logEpoch: String,
    val events: List<WsEvent>,
    val pendingPermissions: List<SessionEvent.PermissionRequested>? = null,
    val pendingQuestions: List<SessionEvent.QuestionRequested>? = null,
    val pendingElicitations: List<SessionEvent.ElicitationRequested>? = null,
    val pendingMcpInstalls: List<JsonElement>? = null,
    val comuState: JsonElement? = null,
) {
    // As in [SessionSubscribeReply].
    override fun toString(): String =
        "SessionSnapshot($sessionId, watermark=$watermark, headSeq=$headSeq, logEpoch=$logEpoch, events=${events.size}, installs=${pendingMcpInstalls?.size})"
}

/** `get_session_cursor` reply (`payloads.rs` `SessionCursorReply`). An unknown session has no epoch and no head. */
@Serializable
data class SessionCursorReply(
    val sessionId: SessionId,
    val watermark: Long,
    val logEpoch: String? = null,
    val headSeq: Long? = null,
)

/** `get_session_payload_tail` request (`src-tauri/src/web/ws/sessions.rs`). [limit] defaults to 50, clamped 1..500. */
@Serializable
data class SessionPayloadTailRequest(val sessionId: SessionId, val limit: Int? = null)

/** `get_session_payload_before` request (`sessions.rs`): the page ending at [beforeSeq], anchor included. */
@Serializable
data class SessionPayloadBeforeRequest(val sessionId: SessionId, val beforeSeq: Long, val limit: Int? = null)

/**
 * A history page (`src-tauri/src/acp/session_payload.rs` `MaterializedSessionPayload`).
 * Restored chats carry no full tool cards: [toolCalls] holds file-change summaries and
 * subagent dispatch cards only. [exhausted] is set on a `_before` page.
 */
@Serializable
data class MaterializedSessionPayload(
    val metadata: SessionPayloadMetadata,
    val messages: List<MaterializedChatMessage>,
    val switches: List<MaterializedAgentSwitch>? = null,
    val toolCalls: List<MaterializedToolCallSummary>? = null,
    /** The last known slash-command list (`commands_update` `availableCommands`), kept raw. */
    val commands: JsonElement? = null,
    val commandsSeq: Long? = null,
    val configOptions: List<SessionConfigOption>? = null,
    val modes: SessionModeState? = null,
    val models: SessionModelState? = null,
    val controlsSeq: Long? = null,
    /**
     * A [SessionUsageReport], kept raw as [commands] is: one odd value must not cost the whole page. Absent when the
     * log has no report, on a `_before` page, and from a computer that does not send it.
     */
    val usage: JsonElement? = null,
    /** A [SessionPlanReport], raw and absent as [usage] is. A plan the agent took back is there without entries. */
    val plan: JsonElement? = null,
    val exhausted: Boolean? = null,
)

/** The newest `usage_update` with tokens in the log, and its place there (`session_payload/progress.rs` `ContextUsage`). */
@Serializable
data class SessionUsageReport(val used: Long, val size: Long, val cost: UsageCost? = null, val seq: Long)

/** The newest `plan_update` in the log, and its place there (`session_payload/progress.rs` `SessionPlan`). */
@Serializable
data class SessionPlanReport(val entries: List<PlanEntry>, val seq: Long)

/**
 * `session_payload.rs` `SessionPayloadMetadata`. A `_before` page trims it to
 * `{id, messageCount, lastSeq}`, so everything else is optional here.
 */
@Serializable
data class SessionPayloadMetadata(
    val id: SessionId,
    val messageCount: Long,
    val lastSeq: Long,
    val agentId: AgentId? = null,
    val agentConfigId: String? = null,
    /** `"Untitled Chat"` when unset. */
    val title: String? = null,
    val cwd: String? = null,
    /** `""` means no project. */
    val projectId: String? = null,
    val createdAt: Long? = null,
    val lastActivityAt: Long? = null,
    val logEpoch: String? = null,
    val status: PersistedSessionStatus? = null,
    /** `true` = named open turn, `false` = ended, absent = derive from the tail. */
    val turnActive: Boolean? = null,
    val lastTurnError: LastTurnError? = null,
    val worktreePath: String? = null,
    val worktreeBranch: String? = null,
    val modelId: String? = null,
    val modelName: String? = null,
    val continuedFrom: SessionId? = null,
    val kind: String? = null,
)

/** How the last turn failed (`session_payload.rs` `LastTurnError`). */
@Serializable
data class LastTurnError(
    val stopReason: StopReason,
    val message: String? = null,
    val code: Long? = null,
    val providerCode: String? = null,
)

/**
 * One folded transcript row (`session_payload.rs` `MaterializedChatMessage`). Ids are
 * `turn:<turnId>` or `user:seq-<n>` for user rows, `snapshot:<role>:<firstSeq>` otherwise.
 */
@Serializable
data class MaterializedChatMessage(
    val id: String,
    val role: ChunkRole,
    val blocks: List<ContentBlock>,
    val streaming: Boolean,
    val timestamp: Long,
    val seq: Long,
    val handoffBoundary: Boolean = false,
    /** A `user_steer`: the message joined the running turn and opened none; its id is `steer:<steerId>`. */
    val steered: Boolean = false,
)

/** An agent-switch marker (`session_payload.rs` `MaterializedAgentSwitch`). */
@Serializable
data class MaterializedAgentSwitch(
    val id: String,
    val fromConfigId: String,
    val toConfigId: String,
    val newSessionId: SessionId,
    val summaryText: String,
    val timestamp: Long,
    val seq: Long,
)

/**
 * `record_agent_switch` request (`crates/troupe-protocol/src/ws/payloads.rs` `RecordAgentSwitchPayload`).
 * The host denies unknown fields, so these five are the whole payload and none has a default the
 * encoder could add or drop. [sessionId] is the session switched away from.
 */
@Serializable
data class RecordAgentSwitchPayload(
    val sessionId: SessionId,
    val fromConfigId: String,
    val toConfigId: String,
    val newSessionId: SessionId,
    val summaryText: String,
)

/** Host-computed line counts of a restored file change (`session_payload.rs` `MaterializedDiffStat`). */
@Serializable
data class DiffStat(val added: Long, val removed: Long)

/** A restored file-change summary or subagent dispatch card (`session_payload.rs` `MaterializedToolCallSummary`). */
@Serializable
data class MaterializedToolCallSummary(
    val toolCallId: String,
    val kind: ToolKind,
    val status: ToolCallStatus? = null,
    val locations: List<ToolCallLocation>? = null,
    val diffStat: DiffStat? = null,
    val title: String? = null,
    val content: JsonElement? = null,
    val subagentMessages: List<JsonElement>? = null,
    val seq: Long,
    val timestamp: Long,
    @SerialName("_meta") val meta: JsonElement? = null,
    /** `true` for a file-change summary never rendered as a card; `false` for a subagent dispatch. */
    val restoredSummary: Boolean,
)

/**
 * `send_prompt` request (`src-tauri/src/web/ws/prompts.rs` `SendPromptPayload`). Send [text]
 * or [content] (blocks win when non-empty). [turnId] must equal the request's `command_id`.
 */
@Serializable
data class SendPromptPayload(
    val agentId: AgentId,
    val sessionId: SessionId,
    val text: String? = null,
    val content: List<ContentBlock>? = null,
    val turnId: TurnId? = null,
    /**
     * What the host records as the user's message when it differs from [content]: the handoff
     * draft, or the composer's own text when the wire frames skills or file mentions
     * (`prompts.rs:84-88`; empty means no override).
     */
    val displayContent: List<ContentBlock>? = null,
)

/**
 * `send_prompt` reply, sent when the turn ends: the stop reason string, or a receipt for a
 * resend of a known turn (`src-tauri/src/web/prompt_turn.rs`). `prompt_complete` stays authoritative.
 */
@Serializable(with = SendPromptReplySerializer::class)
sealed interface SendPromptReply {
    data class Completed(val stopReason: StopReason) : SendPromptReply

    data class Receipt(val receipt: PromptReceipt) : SendPromptReply
}

internal object SendPromptReplySerializer :
    JsonTreeSerializer<SendPromptReply>("dev.usetroupe.android.core.model.SendPromptReply") {
    @Serializable
    private data class ReceiptBody(val receipt: PromptReceipt)

    override fun fromJson(element: JsonElement, json: Json): SendPromptReply {
        if (element is JsonPrimitive && element.isString) {
            return SendPromptReply.Completed(StopReason(element.content))
        }
        return SendPromptReply.Receipt(json.decodeFromJsonElement(ReceiptBody.serializer(), element).receipt)
    }

    override fun toJson(value: SendPromptReply, json: Json): JsonElement = when (value) {
        is SendPromptReply.Completed -> JsonPrimitive(value.stopReason.value)
        is SendPromptReply.Receipt -> json.encodeToJsonElement(ReceiptBody.serializer(), ReceiptBody(value.receipt))
    }
}

/**
 * `steer_prompt` request (`src-tauri/src/web/ws/steer.rs` `SteerPromptPayload`, which denies unknown
 * fields): a message into the running turn. [content] wins over [text] when non-empty; there is no
 * `displayContent`, so the recorded message is the wire form. [steerId] comes back on `user_steer`.
 */
@Serializable
data class SteerPromptPayload(
    val agentId: AgentId,
    val sessionId: SessionId,
    val text: String? = null,
    val content: List<ContentBlock>? = null,
    val steerId: String? = null,
)

/** `steer_prompt` reply. An agent that cannot steer answers the error `unsupported` instead (`steer.rs`). */
@Serializable
data class SteerPromptReply(val outcome: SteerOutcome, val reason: String? = null)

/** What became of a steer (`crates/troupe-protocol/src/ws` `SteerOutcome`). */
@JvmInline
@Serializable
value class SteerOutcome(val value: String) {
    companion object {
        /** The agent took it into the running turn. */
        val Injected = SteerOutcome("injected")

        /** No turn was running: the client sends it as a prompt. */
        val PromptRequired = SteerOutcome("promptRequired")
    }
}

/**
 * A request on one live agent's session: `cancel_prompt` (`prompts.rs` `SessionOnlyPayload`) and
 * `close_session` (`src-tauri/src/web/ws/lifecycle.rs` `CloseSessionPayload`).
 */
@Serializable
data class AgentSessionPayload(val agentId: AgentId, val sessionId: SessionId)

/**
 * `stop_subagent` request (`src-tauri/src/web/ws/subagents.rs` `StopSubagentPayload`): stop one
 * subagent of [rootSessionId], named by its record id (`_meta["termul/subagent"].id`).
 */
@Serializable
data class StopSubagentPayload(val agentId: AgentId, val rootSessionId: SessionId, val subagentId: String)

/** `stop_subagent` reply: [outcome] is `sent` or `already_ended`. */
@Serializable
data class StopSubagentReply(val outcome: String)

/**
 * `respond_permission` request (`src-tauri/src/web/ws/subscribe.rs` `RespondPermissionPayload`).
 * Omit [optionId] to cancel/deny. Keyed by ticket: the socket need not be subscribed.
 */
@Serializable
data class RespondPermissionPayload(
    val agentId: AgentId? = null,
    val requestId: String,
    val optionId: String? = null,
)

/**
 * `answer_question` request (`src-tauri/src/web/ws/subscribe.rs` `AnswerQuestionPayload`). [values]
 * are the picked option values, plus at most one free-text answer where the question allows it
 * (`web/permissions/questions.rs` `try_respond`). Omit [values] to cancel; an empty list is refused.
 * Keyed by ticket like `respond_permission`, and ledgered (`web/command_ledger/class.rs`).
 */
@Serializable
data class AnswerQuestionPayload(
    val agentId: AgentId? = null,
    val questionId: String,
    val values: List<String>? = null,
)

/**
 * `respond_elicitation` request (`src-tauri/src/web/ws/agents.rs` `RespondElicitationPayload`,
 * dispatched in `web/ws/dispatch.rs`). [content] is the answer keyed by field name, sent on
 * [ElicitationAction.Accept] only (`ElicitationPrompt.tsx` `submit`). Keyed by ticket like
 * `answer_question`, and ledgered with a receipt-only replay (`web/command_ledger/class.rs`).
 * The host answers `{}` also when the agent no longer holds the request, and refuses with
 * `VALIDATION_ERROR` or `ELICITATION_FAILED` (`agents.rs` `handle_respond_elicitation`).
 */
@Serializable
data class RespondElicitationPayload(
    val agentId: AgentId,
    val requestId: String,
    val action: ElicitationAction,
    val content: JsonObject? = null,
)

/** How the user answered an elicitation (`src-tauri/src/acp/manager/mod.rs` `respond_elicitation`). */
@Serializable
enum class ElicitationAction {
    @SerialName("accept")
    Accept,

    @SerialName("decline")
    Decline,

    @SerialName("cancel")
    Cancel,
}

/** `set_model` request (`prompts.rs` `SetModelPayload`). */
@Serializable
data class SetModelPayload(val agentId: AgentId, val sessionId: SessionId, val modelId: String)

/** `set_mode` request (`prompts.rs` `SetModePayload`). */
@Serializable
data class SetModePayload(val agentId: AgentId, val sessionId: SessionId, val modeId: String)

/**
 * `set_config_option` request (`prompts.rs` `SetConfigOptionPayload`). [valueId] is a
 * string for a `select` option and a boolean for a `boolean` one.
 */
@Serializable
data class SetConfigOptionPayload(
    val agentId: AgentId,
    val sessionId: SessionId,
    val configId: String,
    val valueId: JsonPrimitive,
)

/**
 * `rename_session` request (`src-tauri/src/web/ws/sessions.rs` `RenameSessionPayload`, which
 * denies unknown fields). The host stores [title] as the chat's own title (`local_alias`), which
 * later agent titles never replace.
 */
@Serializable
data class RenameSessionPayload(val sessionId: SessionId, val title: String)

/** `rename_session` reply: the title the host stored, trimmed and bounded by the host. */
@Serializable
data class RenameSessionReply(val sessionId: SessionId, val title: String? = null)

/**
 * `delete_session` request (`crates/troupe-protocol/src/ws/payloads.rs` `DeleteSessionPayload`).
 * [onlyIfEmpty] is the empty-chat discard; a user's delete leaves it off the wire.
 */
@Serializable
data class DeleteSessionPayload(val sessionId: SessionId, val onlyIfEmpty: Boolean = false)

/**
 * `delete_session` reply (`sessions.rs` `handle_delete_session`): [deleted] is false when the
 * record was already gone, which is still the end state a delete asks for. [kept] answers an
 * [DeleteSessionPayload.onlyIfEmpty] discard of a chat that has messages. An older host answers
 * a bare boolean (`payloads.rs`), read as [deleted].
 */
@Serializable(with = DeleteSessionReplySerializer::class)
data class DeleteSessionReply(val deleted: Boolean, val kept: Boolean = false)

internal object DeleteSessionReplySerializer :
    JsonTreeSerializer<DeleteSessionReply>("dev.usetroupe.android.core.model.DeleteSessionReply") {
    @Serializable
    private data class Body(val deleted: Boolean = false, val kept: Boolean = false)

    override fun fromJson(element: JsonElement, json: Json): DeleteSessionReply {
        if (element is JsonPrimitive && !element.isString) {
            return DeleteSessionReply(deleted = element.content == "true")
        }
        val body = json.decodeFromJsonElement(Body.serializer(), element.asObject("delete_session reply"))
        return DeleteSessionReply(body.deleted, body.kept)
    }

    override fun toJson(value: DeleteSessionReply, json: Json): JsonElement {
        val fields = linkedMapOf<String, JsonElement>("deleted" to JsonPrimitive(value.deleted))
        if (value.kept) fields["kept"] = JsonPrimitive(true)
        return JsonObject(fields)
    }
}
