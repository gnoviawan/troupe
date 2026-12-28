@file:OptIn(ExperimentalSerializationApi::class)

package dev.usetroupe.android.core.model

import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject

/**
 * A typed `/ws` event payload. The wire `type` is the host event name without `acp:`; the
 * payload structs are in `src-tauri/src/acp/events.rs` unless noted. A type this model does
 * not cover decodes to [Unknown], a known type whose payload does not fit to [Malformed].
 */
sealed interface SessionEvent {
    val type: WsEventType

    /** Connection-level: the socket must authenticate (`ws/relay/mod.rs`). Payload `{}`. */
    data object AuthRequired : SessionEvent {
        override val type: WsEventType get() = WsEventType.AuthRequired
    }

    /** Connection-level: the signed-auth challenge (`payloads.rs` `AuthChallenge`). */
    data class AuthChallengeReceived(val challenge: AuthChallenge) : SessionEvent {
        override val type: WsEventType get() = WsEventType.AuthChallenge
    }

    /** `session_created`: seeds the pickers. */
    @Serializable
    data class SessionCreated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val modes: SessionModeState? = null,
        val models: SessionModelState? = null,
        val configOptions: List<SessionConfigOption>? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.SessionCreated
    }

    /**
     * `user_prompt`: the host's echo of an accepted prompt, before any event of its turn
     * (`src-tauri/src/web/prompt_turn.rs`). Bubble id `turn:<turnId>`.
     */
    @Serializable
    data class UserPrompt(
        val agentId: AgentId,
        val sessionId: SessionId,
        val turnId: TurnId? = null,
        val content: List<ContentBlock>,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.UserPrompt
    }

    /**
     * `user_steer`: a message the agent took into its running turn [turnId]. The host numbers it
     * before what the agent wrote after it (`src-tauri/src/web/steer_turn.rs`). Bubble id `steer:<steerId>`.
     */
    @Serializable
    data class UserSteered(
        val agentId: AgentId,
        val sessionId: SessionId,
        val turnId: TurnId? = null,
        val steerId: String? = null,
        val content: List<ContentBlock> = emptyList(),
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.UserSteer
    }

    /**
     * `message_chunk` (lossy). [role] tells visible text (`agent`) from reasoning (`thought`).
     * Same [messageId] = one bubble. A non-empty [parentToolCallId] is subagent text.
     */
    @Serializable
    data class MessageChunk(
        val agentId: AgentId,
        val sessionId: SessionId,
        val role: ChunkRole,
        val content: ContentBlock,
        val messageId: String? = null,
        val parentToolCallId: String? = null,
        val sender: String? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.MessageChunk
    }

    /** `tool_call`: a new card keyed by `toolCallId`. */
    @Serializable
    data class ToolCallStarted(
        val agentId: AgentId,
        val sessionId: SessionId,
        val toolCall: ToolCall,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.ToolCall
    }

    /** `tool_call_update` (lossy): merge into the card. */
    @Serializable
    data class ToolCallUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val update: ToolCallUpdate,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.ToolCallUpdate
    }

    /** `plan_update` (lossy): newest wins. */
    @Serializable
    data class PlanUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val plan: Plan,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.PlanUpdate
    }

    /** `prompt_complete` (idempotent, dedupe by [turnId]): ends "running". */
    @Serializable
    data class PromptCompleted(
        val agentId: AgentId,
        val sessionId: SessionId,
        val stopReason: StopReason,
        val turnId: TurnId? = null,
        val error: TurnErrorSummary? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.PromptComplete
    }

    /** `session_info_update`. [title] is tri-state on the wire. */
    @Serializable(with = SessionInfoUpdatedSerializer::class)
    data class SessionInfoUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val title: TitleChange = TitleChange.Unchanged,
        val compaction: CompactionNotice? = null,
        /** Absent = no change, [JsonNull] = clear the retry line, else the retry notice. */
        val retry: JsonElement? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.SessionInfoUpdate
    }

    /** `local_title_generated` (no `agentId`): the durable title record (`src-tauri/src/acp/manager/history.rs`). */
    @Serializable
    data class LocalTitleGenerated(val sessionId: SessionId, val title: String) : SessionEvent {
        override val type: WsEventType get() = WsEventType.LocalTitleGenerated
    }

    /** `agent_working`: busy outside a turn. Live only. */
    @Serializable
    data class AgentWorking(
        val agentId: AgentId,
        val sessionId: SessionId,
        val working: Boolean,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.AgentWorking
    }

    /**
     * `background_commands`: the whole list of commands [agentId] left running in the chat, as of
     * [revision]; a lower revision from the same agent is stale. Live only
     * (`events.rs` `BackgroundCommandsEvent`, the list flattened from `BackgroundCommandList`).
     */
    @Serializable
    data class BackgroundCommandsUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val revision: Long,
        val commands: List<BackgroundCommand> = emptyList(),
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.BackgroundCommands
    }

    /**
     * `commands_update`: the whole slash-command list the agent offers in this session now
     * (`events.rs` `CommandsUpdateEvent`, `crates/troupe-protocol/src/ws/names.rs`). The newest
     * list replaces the last; the host keeps it for a restore in `MaterializedSessionPayload.commands`.
     */
    @Serializable
    data class CommandsUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val availableCommands: List<AvailableCommand> = emptyList(),
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.CommandsUpdate
    }

    /** `agent_error`: non-fatal. */
    @Serializable
    data class AgentError(
        val agentId: AgentId,
        val sessionId: SessionId? = null,
        val message: String,
        val code: Long? = null,
        val data: JsonElement? = null,
        val providerCode: String? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.AgentError
    }

    /**
     * `permission_request`, also restored from `pendingPermissions`. A host browser-consent
     * ticket (`requestId` starting `host:`) has no [agentId] and a `null` tool call id.
     */
    @Serializable
    data class PermissionRequested(
        val agentId: AgentId? = null,
        val sessionId: SessionId,
        val requestId: String,
        val toolCall: ToolCallUpdate,
        val options: List<PermissionOption>,
        val turnId: TurnId? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.PermissionRequest

        val isHostTicket: Boolean get() = requestId.startsWith("host:")
    }

    /** `permission_resolved`: remove the card everywhere (`src-tauri/src/web/sink/tickets.rs`). */
    @Serializable
    data class PermissionResolved(
        val agentId: AgentId,
        val sessionId: SessionId,
        val requestId: String,
        val answeredBy: String? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.PermissionResolved
    }

    /**
     * `question_request` (`events.rs` `AskUserQuestionEvent`), also restored from
     * `pendingQuestions`, which lists the payloads of the session's unanswered questions oldest
     * first (`web/permissions/questions.rs` `pending_requests`). One question per event. The
     * `_session/question` path leaves [allowFreeText] and [multiSelect] absent; `ask_user` sets them.
     */
    @Serializable
    data class QuestionRequested(
        val agentId: AgentId,
        val sessionId: SessionId,
        val questionId: String,
        val question: String,
        val options: List<QuestionOption>,
        val allowFreeText: Boolean? = null,
        val multiSelect: Boolean? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.QuestionRequest

        /** More than one pick is allowed: the `ask_user` flag or any option's `cardinality: "multi"` (`AskUserQuestion.tsx`). */
        val allowsSeveral: Boolean get() = multiSelect == true || options.any { it.cardinality == QuestionOption.MULTI }
    }

    /**
     * `question_cancelled` (`events.rs` `QuestionCancelledEvent`): the agent withdrew the question,
     * or a parent answered it for its subagent (`acp/host_mcp/parent/ask.rs`, `subagents.rs`).
     */
    @Serializable
    data class QuestionCancelled(
        val agentId: AgentId,
        val sessionId: SessionId,
        val questionId: String,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.QuestionCancelled
    }

    /**
     * `elicitation_request` (`events.rs` `ElicitationRequestEvent`): an MCP elicitation the agent
     * forwarded, answered with `respond_elicitation`. Also restored from `pendingElicitations`,
     * the session's unanswered requests oldest first (`web/permissions/elicitations.rs`
     * `pending_requests`). A [ElicitationMode.Form] request carries [fields] and no [url]; a
     * [ElicitationMode.Url] request carries a [url] the host checked is safe to open on a remote
     * device and no fields (`acp/manager/driver.rs` `CreateElicitationRequest`). No event says
     * one was answered: it leaves on the answer, its agent's turn end, or the next pending list.
     */
    @Serializable
    data class ElicitationRequested(
        val agentId: AgentId,
        val sessionId: SessionId,
        val requestId: String,
        val mode: ElicitationMode,
        val message: String,
        val url: String? = null,
        val fields: List<ElicitationField>,
        /** Each choice field may take a typed answer outside its options (`_meta["cognition.ai/allowOther"]`). */
        val allowOther: Boolean,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.ElicitationRequest
    }

    /** `models_update`: replaces the model list. */
    @Serializable
    data class ModelsUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val models: SessionModelState,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.ModelsUpdate
    }

    /** `mode_update`. */
    @Serializable
    data class ModeUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val currentModeId: String,
        val availableModes: List<SessionMode>? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.ModeUpdate
    }

    /** `config_options_update`: model picker = `category: "model"`, thinking = `"thought_level"`. */
    @Serializable
    data class ConfigOptionsUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val configOptions: List<SessionConfigOption>,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.ConfigOptionsUpdate
    }

    /**
     * `agent_switch` (`events.rs` `AgentSwitchEvent`): the durable marker on the session switched
     * away from ([sessionId]); the conversation continues in [newSessionId]. The host numbers one
     * record and delivers it live under the same seq (`acp/manager/history.rs` `record_agent_switch`),
     * so the history page's `switch:seq-<n>` marker is this event.
     */
    @Serializable
    data class AgentSwitched(
        val agentId: AgentId,
        val sessionId: SessionId,
        val fromConfigId: String,
        val toConfigId: String,
        val newSessionId: SessionId,
        val summaryText: String,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.AgentSwitch
    }

    /**
     * `usage_update` (`events.rs` `UsageUpdateEvent`): the tokens in the agent's context window.
     * [used] and [size] are 0 on a report that only carries a plan limit ([rateLimit], or
     * [limitReached] when it blocks the chat).
     */
    @Serializable
    data class UsageUpdated(
        val agentId: AgentId,
        val sessionId: SessionId,
        val used: Long,
        val size: Long,
        val cost: UsageCost? = null,
        val rateLimit: JsonElement? = null,
        val limitReached: JsonElement? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.UsageUpdate
    }

    /**
     * `mcp_install_request` (`acp/host_mcp/parent/mcp_install/mod.rs` `Card`): the agent asks to add
     * a connector. Live only, and listed in `pendingMcpInstalls`. The host sends it again with the
     * same [requestId] to change the card: a fresh [consent] with its [planId] and [launchDigest],
     * or an [error] such as an expired review.
     */
    @Serializable
    data class InstallRequested(
        val agentId: AgentId,
        val sessionId: SessionId,
        val requestId: String,
        val name: String,
        val title: String,
        val transport: String? = null,
        val form: InstallForm,
        val consent: InstallReview? = null,
        val planId: String? = null,
        val launchDigest: String? = null,
        val error: String? = null,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.McpInstallRequest
    }

    /** `mcp_install_resolved` (`mcp_install/mod.rs` `Resolved`): the request ended, on this device or another. */
    @Serializable
    data class InstallResolved(
        val agentId: AgentId,
        val sessionId: SessionId,
        val requestId: String,
        /** `installed`, `already_exists`, `declined`, `cancelled`, `error` or `unsupported`. */
        val outcome: String,
        val name: String? = null,
        val serverId: String? = null,
        @EncodeDefault val nextSteps: List<InstallNextStep> = emptyList(),
        /** The new connector needs a sign-in before it works. */
        @EncodeDefault val oauth: Boolean = false,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.McpInstallResolved
    }

    /** `mcp_registry_changed` (`mcp_install/mod.rs`): the host added a connector to the list itself. */
    @Serializable
    data class ConnectorsChanged(
        val agentId: AgentId,
        val sessionId: SessionId,
        val serverId: String,
        val name: String,
    ) : SessionEvent {
        override val type: WsEventType get() = WsEventType.McpRegistryChanged
    }

    /** An event type this model does not cover; the payload is kept verbatim. It can name an account, so [toString] leaves it out. */
    data class Unknown(override val type: WsEventType, val payload: JsonElement) : SessionEvent {
        override fun toString(): String = "Unknown($type)"
    }

    /** A covered event type whose payload does not decode; kept so the stream never fails on it. */
    data class Malformed(override val type: WsEventType, val payload: JsonElement, val reason: String) : SessionEvent {
        // [reason] quotes the payload.
        override fun toString(): String = "Malformed($type)"
    }
}

/** What the session cost so far, when the agent reports it (`events.rs` `UsageCostEvent`). */
@Serializable
data class UsageCost(val amount: Double, val currency: String)

/**
 * One answer a `question_request` offers (`events.rs` `QuestionOption`). [value] is what
 * `answer_question` sends back; agents mark a suggested option with a trailing "(Recommended)"
 * in [label] (`question-panel.tsx` `parseOptionLabel`).
 */
@Serializable
data class QuestionOption(
    val value: String,
    val label: String,
    val description: String? = null,
    /** `single`, `multi` or absent (single). */
    val cardinality: String? = null,
) {
    companion object {
        const val MULTI: String = "multi"
    }
}

/**
 * One primitive field of an elicitation form (`events.rs` `ElicitationField`). Its answer goes
 * into `respond_elicitation.content` under [name]. [title] is the header chip and [description]
 * the question under it; a UI falls back to [name] when [title] is absent (`ElicitationPrompt.tsx`).
 * Only the choice kinds carry [options].
 */
@Serializable
data class ElicitationField(
    val name: String,
    val kind: ElicitationFieldKind,
    val required: Boolean,
    val title: String? = null,
    val description: String? = null,
    val options: List<ElicitationOption>,
)

/**
 * One choice of an `enum` or `multi-enum` field (`events.rs` `ElicitationOption`). [value] is what
 * goes back in the answer, [label] what to show.
 */
@Serializable
data class ElicitationOption(
    val value: String,
    val label: String,
    val description: String? = null,
)

/** The failure behind an `error` or `timeout` terminator (`events.rs` `TurnErrorSummary`). */
@Serializable
data class TurnErrorSummary(val message: String, val code: Long? = null, val providerCode: String? = null)

/** A compaction marker on `session_info_update` (`events.rs` `OpenCodeCompactionNotice`). */
@Serializable
data class CompactionNotice(
    val status: String,
    val messageId: String? = null,
    val reason: String? = null,
    val errorMessage: String? = null,
)

/** `session_info_update.title`: absent = [Unchanged], `null` = [Cleared], a string = [Set]. */
sealed interface TitleChange {
    data object Unchanged : TitleChange

    data object Cleared : TitleChange

    data class Set(val title: String) : TitleChange
}

internal object SessionInfoUpdatedSerializer :
    JsonTreeSerializer<SessionEvent.SessionInfoUpdated>("dev.usetroupe.android.core.model.SessionInfoUpdated") {
    @Serializable
    private data class Fields(
        val agentId: AgentId,
        val sessionId: SessionId,
        val compaction: CompactionNotice? = null,
    )

    override fun fromJson(element: JsonElement, json: Json): SessionEvent.SessionInfoUpdated {
        val obj = element.asObject("session_info_update")
        val fields = json.decodeFromJsonElement(Fields.serializer(), obj)
        val title = when (val raw = obj["title"]) {
            null -> TitleChange.Unchanged
            JsonNull -> TitleChange.Cleared
            else -> TitleChange.Set(
                obj.string("title") ?: throw SerializationException("title is not a string: $raw"),
            )
        }
        return SessionEvent.SessionInfoUpdated(fields.agentId, fields.sessionId, title, fields.compaction, obj["retry"])
    }

    override fun toJson(value: SessionEvent.SessionInfoUpdated, json: Json): JsonElement = buildJsonObject {
        val fields = json.encodeToJsonElement(
            Fields.serializer(),
            Fields(value.agentId, value.sessionId, value.compaction),
        ) as JsonObject
        fields.forEach { (key, field) -> put(key, field) }
        when (val title = value.title) {
            TitleChange.Unchanged -> Unit
            TitleChange.Cleared -> put("title", JsonNull)
            is TitleChange.Set -> put("title", JsonPrimitive(title.title))
        }
        value.retry?.let { put("retry", it) }
    }
}

/** Types `/ws` event payloads. */
object SessionEvents {
    /** Types one payload. Never throws: see [SessionEvent.Unknown] and [SessionEvent.Malformed]. */
    fun decode(type: WsEventType, payload: JsonElement): SessionEvent {
        val serializer = serializerFor(type)
        val decoded = when {
            type == WsEventType.AuthRequired -> runCatching { SessionEvent.AuthRequired }
            type == WsEventType.AuthChallenge -> runCatching {
                SessionEvent.AuthChallengeReceived(TroupeJson.decodeFromJsonElement(AuthChallenge.serializer(), payload))
            }
            serializer != null -> runCatching { TroupeJson.decodeFromJsonElement(serializer, payload) }
            else -> return SessionEvent.Unknown(type, payload)
        }
        return decoded.getOrElse { SessionEvent.Malformed(type, payload, it.message ?: it.toString()) }
    }

    /** The payload JSON of [event], as the host writes it. */
    fun encode(event: SessionEvent): JsonElement = when (event) {
        SessionEvent.AuthRequired -> JsonObject(emptyMap())
        is SessionEvent.AuthChallengeReceived ->
            TroupeJson.encodeToJsonElement(AuthChallenge.serializer(), event.challenge)
        is SessionEvent.SessionCreated -> TroupeJson.encodeToJsonElement(SessionEvent.SessionCreated.serializer(), event)
        is SessionEvent.UserPrompt -> TroupeJson.encodeToJsonElement(SessionEvent.UserPrompt.serializer(), event)
        is SessionEvent.UserSteered -> TroupeJson.encodeToJsonElement(SessionEvent.UserSteered.serializer(), event)
        is SessionEvent.UsageUpdated -> TroupeJson.encodeToJsonElement(SessionEvent.UsageUpdated.serializer(), event)
        is SessionEvent.MessageChunk -> TroupeJson.encodeToJsonElement(SessionEvent.MessageChunk.serializer(), event)
        is SessionEvent.ToolCallStarted ->
            TroupeJson.encodeToJsonElement(SessionEvent.ToolCallStarted.serializer(), event)
        is SessionEvent.ToolCallUpdated ->
            TroupeJson.encodeToJsonElement(SessionEvent.ToolCallUpdated.serializer(), event)
        is SessionEvent.PlanUpdated -> TroupeJson.encodeToJsonElement(SessionEvent.PlanUpdated.serializer(), event)
        is SessionEvent.PromptCompleted ->
            TroupeJson.encodeToJsonElement(SessionEvent.PromptCompleted.serializer(), event)
        is SessionEvent.SessionInfoUpdated -> TroupeJson.encodeToJsonElement(SessionInfoUpdatedSerializer, event)
        is SessionEvent.LocalTitleGenerated ->
            TroupeJson.encodeToJsonElement(SessionEvent.LocalTitleGenerated.serializer(), event)
        is SessionEvent.AgentWorking -> TroupeJson.encodeToJsonElement(SessionEvent.AgentWorking.serializer(), event)
        is SessionEvent.BackgroundCommandsUpdated ->
            TroupeJson.encodeToJsonElement(SessionEvent.BackgroundCommandsUpdated.serializer(), event)
        is SessionEvent.CommandsUpdated ->
            TroupeJson.encodeToJsonElement(SessionEvent.CommandsUpdated.serializer(), event)
        is SessionEvent.AgentError -> TroupeJson.encodeToJsonElement(SessionEvent.AgentError.serializer(), event)
        is SessionEvent.PermissionRequested ->
            TroupeJson.encodeToJsonElement(SessionEvent.PermissionRequested.serializer(), event)
        is SessionEvent.PermissionResolved ->
            TroupeJson.encodeToJsonElement(SessionEvent.PermissionResolved.serializer(), event)
        is SessionEvent.QuestionRequested ->
            TroupeJson.encodeToJsonElement(SessionEvent.QuestionRequested.serializer(), event)
        is SessionEvent.QuestionCancelled ->
            TroupeJson.encodeToJsonElement(SessionEvent.QuestionCancelled.serializer(), event)
        is SessionEvent.ElicitationRequested ->
            TroupeJson.encodeToJsonElement(SessionEvent.ElicitationRequested.serializer(), event)
        is SessionEvent.ModelsUpdated -> TroupeJson.encodeToJsonElement(SessionEvent.ModelsUpdated.serializer(), event)
        is SessionEvent.ModeUpdated -> TroupeJson.encodeToJsonElement(SessionEvent.ModeUpdated.serializer(), event)
        is SessionEvent.ConfigOptionsUpdated ->
            TroupeJson.encodeToJsonElement(SessionEvent.ConfigOptionsUpdated.serializer(), event)
        is SessionEvent.AgentSwitched -> TroupeJson.encodeToJsonElement(SessionEvent.AgentSwitched.serializer(), event)
        is SessionEvent.InstallRequested ->
            TroupeJson.encodeToJsonElement(SessionEvent.InstallRequested.serializer(), event)
        is SessionEvent.InstallResolved -> TroupeJson.encodeToJsonElement(SessionEvent.InstallResolved.serializer(), event)
        is SessionEvent.ConnectorsChanged ->
            TroupeJson.encodeToJsonElement(SessionEvent.ConnectorsChanged.serializer(), event)
        is SessionEvent.Unknown -> event.payload
        is SessionEvent.Malformed -> event.payload
    }

    /** The event as a full envelope, for fakes and tests. */
    fun envelope(sid: SessionId?, seq: Long, event: SessionEvent): WsEvent = WsEvent(sid, seq, event.type, encode(event))

    private fun serializerFor(type: WsEventType): DeserializationStrategy<SessionEvent>? = when (type) {
        WsEventType.SessionCreated -> SessionEvent.SessionCreated.serializer()
        WsEventType.UserPrompt -> SessionEvent.UserPrompt.serializer()
        WsEventType.UserSteer -> SessionEvent.UserSteered.serializer()
        WsEventType.UsageUpdate -> SessionEvent.UsageUpdated.serializer()
        WsEventType.MessageChunk -> SessionEvent.MessageChunk.serializer()
        WsEventType.ToolCall -> SessionEvent.ToolCallStarted.serializer()
        WsEventType.ToolCallUpdate -> SessionEvent.ToolCallUpdated.serializer()
        WsEventType.PlanUpdate -> SessionEvent.PlanUpdated.serializer()
        WsEventType.PromptComplete -> SessionEvent.PromptCompleted.serializer()
        WsEventType.SessionInfoUpdate -> SessionInfoUpdatedSerializer
        WsEventType.LocalTitleGenerated -> SessionEvent.LocalTitleGenerated.serializer()
        WsEventType.AgentWorking -> SessionEvent.AgentWorking.serializer()
        WsEventType.BackgroundCommands -> SessionEvent.BackgroundCommandsUpdated.serializer()
        WsEventType.CommandsUpdate -> SessionEvent.CommandsUpdated.serializer()
        WsEventType.AgentError -> SessionEvent.AgentError.serializer()
        WsEventType.PermissionRequest -> SessionEvent.PermissionRequested.serializer()
        WsEventType.PermissionResolved -> SessionEvent.PermissionResolved.serializer()
        WsEventType.QuestionRequest -> SessionEvent.QuestionRequested.serializer()
        WsEventType.QuestionCancelled -> SessionEvent.QuestionCancelled.serializer()
        WsEventType.ElicitationRequest -> SessionEvent.ElicitationRequested.serializer()
        WsEventType.ModelsUpdate -> SessionEvent.ModelsUpdated.serializer()
        WsEventType.ModeUpdate -> SessionEvent.ModeUpdated.serializer()
        WsEventType.ConfigOptionsUpdate -> SessionEvent.ConfigOptionsUpdated.serializer()
        WsEventType.AgentSwitch -> SessionEvent.AgentSwitched.serializer()
        WsEventType.McpInstallRequest -> SessionEvent.InstallRequested.serializer()
        WsEventType.McpInstallResolved -> SessionEvent.InstallResolved.serializer()
        WsEventType.McpRegistryChanged -> SessionEvent.ConnectorsChanged.serializer()
        else -> null
    }
}
