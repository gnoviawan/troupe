package dev.usetroupe.android.core.model

import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull

// Watch requests, replies and the typed state/delta bodies
// (`crates/troupe-protocol/src/ws/watch.rs`; `src-tauri/src/web/watch/sources.rs`).

/** `watch` / `unwatch` request (`names.rs` `WsWatchName` + scope). `projects`, `chat_history`, `chat_activity`, `agents` use scope `""`. */
@Serializable
data class WatchPayload(val watch: WsWatchName, val scope: String)

/** `watch` reply; the full state frame is queued before it (`watch.rs` `WsWatchReply`). */
@Serializable
data class WsWatchReply(val watch: WsWatchName, val scope: String, val revision: WatchRevision)

/** `unwatch` reply (`src-tauri/src/web/ws/watch.rs`). */
@Serializable
data class UnwatchReply(val watch: WsWatchName, val scope: String)

/** `projects` state and every delta: the full list (`src-tauri/src/web/project_registry/mod.rs` `ProjectListPayload`). */
@Serializable
data class ProjectList(val projects: List<ProjectSummary>, val defaultProjectId: ProjectId? = null)

/** `project_registry/mod.rs` `ProjectSummary`. A project without [path] cannot start chats. */
@Serializable
data class ProjectSummary(
    val id: ProjectId,
    val name: String,
    /** A desktop `ProjectColor` token. */
    val color: String,
    val path: String? = null,
    val isArchived: Boolean,
    /** The host default, not this device's active project. */
    val isDefault: Boolean,
)

/**
 * `set_default_project` request (`src-tauri/src/web/ws/projects.rs` `SetDefaultProjectPayload`).
 * The host answers `{}` and every device sees the new default in the `projects` watch; an
 * unknown, archived or pathless project is `not_found`.
 */
@Serializable
data class SetDefaultProjectPayload(val projectId: ProjectId)

/**
 * `update_project` request (`src-tauri/src/web/ws/projects.rs:251-260` `UpdateProjectPayload`):
 * every field but [projectId] is optional and left out when null. The host answers `{}` and every
 * device sees the change in the `projects` watch. This app sends a new [name] only.
 */
@Serializable
data class UpdateProjectPayload(val projectId: ProjectId, val name: String? = null)

/**
 * `chat_history` delta: the chats whose index entry changed, ids only; empty = changed in
 * bulk. Refetch with `list_persisted_sessions` (`watch.rs` `ChatHistoryWatchDelta`).
 */
@Serializable
data class ChatHistoryDelta(
    val changed: List<SessionId>,
    /** `"worktree_branch_renamed"` or absent. */
    val event: String? = null,
    val payload: JsonElement? = null,
)

/** The newest turn end the host saw for a chat (`watch.rs` `ChatTurnEnd`); pass it to `mark_chat_read`. */
@Serializable
data class ChatTurnEnd(val seq: Long, val logEpoch: String)

/** What every chat list shows for one chat (`watch.rs` `ChatActivityRecord`). */
@Serializable
data class ChatActivityRecord(
    /** A turn is open or the agent works outside one: "running". */
    val busy: Boolean,
    /** A permission, question or elicitation waits: "needs input". */
    val needsYou: Boolean,
    val unread: Boolean,
    val turnEnd: ChatTurnEnd? = null,
    /** Absent or `null` when the host has no persisted record of the chat. */
    val projectId: ProjectId? = null,
)

/** `chat_activity` state, keyed by session id (`watch.rs` `ChatActivityWatchState`). Records reset on host restart. */
@Serializable
data class ChatActivityState(val sessions: Map<String, ChatActivityRecord>)

/** `chat_activity` delta: one chat's record as it stands, flattened with its id (`watch.rs` `ChatActivityWatchDelta`). */
@Serializable
data class ChatActivityDelta(
    val sessionId: SessionId,
    val busy: Boolean,
    val needsYou: Boolean,
    val unread: Boolean,
    val turnEnd: ChatTurnEnd? = null,
    val projectId: ProjectId? = null,
) {
    val record: ChatActivityRecord get() = ChatActivityRecord(busy, needsYou, unread, turnEnd, projectId)
}

/** `agents` delta: an agent-level fact; a v1 client refreshes `list_agents` (`watch.rs` `AgentsWatchDelta`). */
@Serializable
data class AgentsDelta(val event: AgentsWatchEvent, val payload: JsonElement) {
    // A sign-in delta holds the link and the code.
    override fun toString(): String = "AgentsDelta(event=$event)"
}

/** `store` state and delta (`watch.rs` `StoreWatchState`). */
@Serializable
data class StoreWatchState(val exists: Boolean, val value: JsonElement? = null) {
    // A stored value can hold a connector's secrets.
    override fun toString(): String = "StoreWatchState(exists=$exists)"
}

/** A typed watch frame body. */
sealed interface WatchUpdate {
    /** `projects` state or delta; both carry the full list. */
    data class Projects(val list: ProjectList) : WatchUpdate

    data class ChatHistoryState(val sessions: List<PersistedSessionSummary>) : WatchUpdate

    data class ChatHistoryChanged(val delta: ChatHistoryDelta) : WatchUpdate

    data class ChatActivity(val state: ChatActivityState) : WatchUpdate

    data class ChatActivityChanged(val delta: ChatActivityDelta) : WatchUpdate

    data class ChatDetails(val state: ChatDetailsState) : WatchUpdate

    data class ChatDetailsChanged(val delta: ChatDetailsDelta) : WatchUpdate

    data class AgentsState(val agents: List<WsAgentSummary>) : WatchUpdate

    data class AgentsChanged(val delta: AgentsDelta) : WatchUpdate

    data class Store(val state: StoreWatchState) : WatchUpdate

    /** `terminals` state or delta; both carry the project's whole set. */
    data class Terminals(val state: TerminalsWatchState) : WatchUpdate

    /** `{"resync": true}`: the host could not queue the previous delta; re-send `watch` (`watch.rs` `WatchResyncDelta`). */
    data object Resync : WatchUpdate

    /** A watch this model does not cover, kept verbatim. */
    data class Unknown(val watch: WsWatchName, val body: JsonElement) : WatchUpdate {
        override fun toString(): String = "Unknown($watch)"
    }

    /** A covered watch whose body does not decode. */
    data class Malformed(val watch: WsWatchName, val body: JsonElement, val reason: String) : WatchUpdate {
        // [reason] quotes the body.
        override fun toString(): String = "Malformed($watch)"
    }
}

/** One terminal of the `terminals` watch (`watch.rs` `WsTerminalSetEntry`). It never carries a claim. */
@Serializable
data class TerminalSetEntry(
    val terminalId: String,
    val projectId: String,
    val cwd: String,
    /** A web connection holds a live attachment. */
    val attached: Boolean,
)

/** `terminals` state and delta: the project's terminals as they are now (`watch.rs` `TerminalsWatchState`). */
@Serializable
data class TerminalsWatchState(val terminals: List<TerminalSetEntry>)

/** Types watch frame bodies. */
object WatchUpdates {
    /** Never throws: see [WatchUpdate.Unknown] and [WatchUpdate.Malformed]. */
    fun decode(frame: WsWatchFrame): WatchUpdate {
        val body = when (frame) {
            is WsWatchFrame.State -> frame.state
            is WsWatchFrame.Delta -> frame.delta
        }
        if (frame is WsWatchFrame.Delta && isResync(body)) return WatchUpdate.Resync
        val isState = frame is WsWatchFrame.State
        return runCatching {
            when (frame.watch) {
                WsWatchName.Projects -> WatchUpdate.Projects(parse(ProjectList.serializer(), body))
                WsWatchName.ChatHistory -> if (isState) {
                    WatchUpdate.ChatHistoryState(parse(ListSerializer(PersistedSessionSummary.serializer()), body))
                } else {
                    WatchUpdate.ChatHistoryChanged(parse(ChatHistoryDelta.serializer(), body))
                }
                WsWatchName.ChatActivity -> if (isState) {
                    WatchUpdate.ChatActivity(parse(ChatActivityState.serializer(), body))
                } else {
                    WatchUpdate.ChatActivityChanged(parse(ChatActivityDelta.serializer(), body))
                }
                WsWatchName.ChatDetails -> if (isState) {
                    WatchUpdate.ChatDetails(parse(ChatDetailsState.serializer(), body))
                } else {
                    WatchUpdate.ChatDetailsChanged(parse(ChatDetailsDelta.serializer(), body))
                }
                WsWatchName.Agents -> if (isState) {
                    WatchUpdate.AgentsState(parse(ListSerializer(WsAgentSummary.serializer()), body))
                } else {
                    WatchUpdate.AgentsChanged(parse(AgentsDelta.serializer(), body))
                }
                WsWatchName.Store -> WatchUpdate.Store(parse(StoreWatchState.serializer(), body))
                WsWatchName.Terminals -> WatchUpdate.Terminals(parse(TerminalsWatchState.serializer(), body))
                else -> WatchUpdate.Unknown(frame.watch, body)
            }
        }.getOrElse { WatchUpdate.Malformed(frame.watch, body, it.message ?: it.toString()) }
    }

    private fun <T> parse(serializer: DeserializationStrategy<T>, body: JsonElement): T =
        TroupeJson.decodeFromJsonElement(serializer, body)

    private fun isResync(body: JsonElement): Boolean =
        (body as? JsonObject)?.get("resync")?.let { (it as? JsonPrimitive)?.booleanOrNull } == true
}
